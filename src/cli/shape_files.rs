//! The files that `--shapes` names.
use super::{args::Args, input::Loader, metadata::Input, store::Handle, work::Work};
use crate::engine::{ShapesApart, delivery::Nowhere};
use std::sync::Arc;

/// Shapes that are no data, read and checked before anything runs.
pub(super) struct ShapeFiles {
    pub shapes: ShapesApart,
    /// What the metadata says about each file.
    // bounded: one per command-line argument.
    pub described: Vec<Input>,
}
impl ShapeFiles {
    /// `None` if there is no such file.
    ///
    /// # Errors
    /// A file that cannot be read, or shapes that cannot be used.
    pub fn read(args: &Args) -> anyhow::Result<Option<Self>> {
        if args.shapes.is_empty() {
            return Ok(None);
        }
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        let files = runtime.enable_time().build()?.block_on(Self::load(args))?;
        if files.shapes.shapes.is_empty() && args.lacks_checks() {
            anyhow::bail!(Args::NO_CHECKS);
        }
        Ok(Some(files))
    }
    /// The files go through a store of their own, like an input.
    async fn load(args: &Args) -> anyhow::Result<Self> {
        let storage = Handle::open(args.shape_settings(), || Ok(Arc::new(Nowhere)))?;
        let loader = Loader {
            storage: storage.clone(),
            work: Arc::new(Work::new(args.max_steps.get())),
            // Their blank nodes are none of the data.
            first_scope: args.inputs.len(),
            args: Arc::new(args.for_shapes()),
        };
        let described = loader.load().await?;
        Ok(Self {
            shapes: ShapesApart::read(&storage, &args.wanted_rules()).await?,
            described,
        })
    }
}
