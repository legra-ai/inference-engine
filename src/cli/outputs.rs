//! The files that a run writes.
use super::{
    args::Args,
    metadata::{Described, Metadata},
    output::{Output, Style},
    overturned::RuleOrigin,
    store::{Handle, Results},
    writer::{Writer, WriterThread},
};
use crate::engine::{
    Delivery, ShaclOutcome,
    delivery::{DeliveryPart, Record},
};
use std::{io, pin::Pin, sync::Arc};

/// Where the facts go, and the metadata if that is another file. Each has a thread.
pub(super) struct Outputs {
    facts: FormattedFile,
    metadata: Option<FormattedFile>,
    // bounded: two.
    threads: Vec<WriterThread>,
}
impl Outputs {
    /// Open the store and, if its scratch folder is usable, the files.
    pub fn open(args: &Args) -> io::Result<(Self, Handle)> {
        let mut outputs = None;
        let storage = Handle::open(args.settings(), || {
            let opened = outputs.insert(Self::start(args)?);
            Ok(Arc::new(opened.facts.clone()) as Arc<dyn Delivery>)
        })?;
        let outputs = outputs.ok_or_else(|| io::Error::other("a run has an output"))?;
        Ok((outputs, storage))
    }
    fn start(args: &Args) -> io::Result<Self> {
        let scratch = args.scratch_dir.clone().unwrap_or_else(std::env::temp_dir);
        let (writer, thread) = Writer::start(args, args.facts(), &scratch)?;
        let mut threads = vec![thread];
        let metadata = match args.metadata_output.as_deref() {
            Some(path) => {
                let style = Style::metadata_file(args, path)?;
                let (writer, thread) = Writer::start(args, Some(path), &scratch)?;
                threads.push(thread);
                Some(FormattedFile { style, writer })
            }
            None => None,
        };
        let style = Style::facts(args)?;
        Ok(Self {
            facts: FormattedFile { style, writer },
            metadata,
            threads,
        })
    }
    /// Completes with the reason when the output of the facts stops by itself.
    pub async fn stopped(&self) -> io::Error {
        self.facts.writer.stopped().await
    }
    /// Write the metadata, if any, and complete the files. Returns what the
    /// metadata says.
    pub async fn finish(
        &self,
        metadata: Option<&Metadata>,
        results: &Results,
        shacl: &ShaclOutcome,
        origin: &RuleOrigin,
    ) -> io::Result<Described> {
        let mut described = Described::default();
        if let Some(metadata) = metadata {
            let FormattedFile { style, writer } = self.metadata.as_ref().unwrap_or(&self.facts);
            described = metadata
                .write(results, shacl, origin, *style, writer)
                .await?;
        }
        let files = || self.metadata.iter().chain([&self.facts]);
        // No old file is replaced before all new ones are complete.
        for file in files() {
            file.writer.complete().await?;
        }
        for file in files() {
            file.writer.publish().await?;
        }
        Ok(described)
    }
    /// Wait until everything is written. Drop every handle of the store first.
    pub fn join(self) -> io::Result<()> {
        let Self {
            facts,
            metadata,
            threads,
        } = self;
        // A thread ends when nobody can write to it.
        drop((facts, metadata));
        for thread in threads {
            let ended = thread.join();
            ended.map_err(|_| io::Error::other("the output thread panicked"))?;
        }
        Ok(())
    }
}

/// A file, and how records are written to it.
#[derive(Clone)]
struct FormattedFile {
    style: Style,
    writer: Writer,
}
impl Delivery for FormattedFile {
    fn part(&self) -> Box<dyn DeliveryPart> {
        Box::new(FormattedPart {
            output: Output::new(self.style),
            writer: self.writer.clone(),
        })
    }
}
/// Records that one task formats.
struct FormattedPart {
    output: Output,
    writer: Writer,
}
impl FormattedPart {
    /// Formatted bytes that a task collects before it writes them.
    const BYTES: usize = 256 * 1024;
}
impl DeliveryPart for FormattedPart {
    fn add(&mut self, record: Record<'_>) -> io::Result<()> {
        self.output.record(record)
    }
    fn is_full(&self) -> bool {
        self.output.bytes.len() >= Self::BYTES
    }
    fn pass_on(&mut self) -> Pin<Box<dyn Future<Output = io::Result<()>> + Send + '_>> {
        let bytes = std::mem::take(&mut self.output.bytes);
        Box::pin(self.writer.write(bytes))
    }
}
