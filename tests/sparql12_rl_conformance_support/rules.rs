//! A set of rules, and what the engine says about it.
use datalog_conformance::Level;
use inference_engine::sparql_rl::{
    CheckError, CheckedRuleSet, ExecutableRuleSet, ParseError, ParseOptions, RuleLimits, RuleSet,
};
use sparql_conformance::{
    Part,
    conformance_core::{
        index::MediaType,
        judge::{Answer, ProductErrorKind},
        product::Input,
        profile::ProfileToken,
    },
};
use tokio::io::AsyncReadExt;

pub struct Rules {
    rules: RuleSet,
    limits: RuleLimits,
}
impl Rules {
    /// The profiles of rules that have layers.
    const LAYERS: [fn() -> ProfileToken; 3] = [
        || Part::RulesStratified12.profile().into(),
        || Level::Stratified.into(),
        || Level::StratifiedAggregates.into(),
    ];
    pub fn are_in(media_type: &MediaType) -> bool {
        media_type.as_str() == "application/sparql-rl"
    }
    /// Read a text. An error of the outer result is about the test, and not about the text.
    async fn parse(document: &Input) -> Result<Result<Self, ParseError>, Answer> {
        let internal = |error: String| Answer::error(ProductErrorKind::Internal, error);
        let mut text = String::new();
        let reader = document.open().await;
        let mut reader = reader.map_err(|error| internal(error.to_string()))?;
        let read = reader.read_to_string(&mut text).await;
        read.map_err(|error| internal(error.to_string()))?;
        let base = document.base().map(|base| base.as_str().parse());
        let options = ParseOptions {
            base: base
                .transpose()
                .map_err(|_| internal("the base is no IRI".to_owned()))?,
            ..ParseOptions::default()
        };
        let limits = RuleLimits::standard();
        let rules = RuleSet::parse(&text, &options, &limits);
        Ok(rules.map(|rules| Self { rules, limits }))
    }
    pub async fn read(document: &Input) -> Result<Self, Answer> {
        Self::parse(document).await?.map_err(|error| {
            let kind = match error {
                ParseError::Syntax(_) => ProductErrorKind::Syntax,
                _ => ProductErrorKind::Limit,
            };
            Answer::error(kind, error.to_string())
        })
    }
    /// Whether the text follows the grammar.
    pub async fn reading(document: &Input) -> Result<Answer, Answer> {
        match Self::parse(document).await? {
            Ok(_) => Ok(Answer::Accepted),
            Err(ParseError::Syntax(_)) => Ok(Answer::Refused),
            Err(limit) => Err(Answer::error(ProductErrorKind::Limit, limit.to_string())),
        }
    }
    /// Whether each set of rules is well-formed, or has layers.
    pub async fn membership(documents: &[Input], profile: &ProfileToken) -> Result<Answer, Answer> {
        for document in documents {
            let rules = Self::read(document).await?;
            let is_member = if *profile == Part::RulesWellFormed12.profile().into() {
                rules.rules.check_well_formed().is_ok()
            } else if Self::LAYERS.iter().any(|layers| *profile == layers()) {
                match rules.checked() {
                    Ok(_) => true,
                    Err(CheckError::Unstratifiable(_)) => false,
                    Err(error) => return Err(Self::unusable(&error)),
                }
            } else {
                return Err(Answer::Unsupported(format!("{profile} is not checked")));
            };
            if !is_member {
                return Ok(Answer::NotMember);
            }
        }
        Ok(Answer::Member)
    }
    pub fn executable(self) -> Result<ExecutableRuleSet, Answer> {
        let checked = self.checked().map_err(|error| Self::unusable(&error))?;
        let executable = checked.executable(&self.limits);
        executable.map_err(|error| Answer::error(ProductErrorKind::Internal, error.to_string()))
    }
    fn checked(&self) -> Result<CheckedRuleSet, CheckError> {
        self.rules.clone().check(&self.limits)
    }
    fn unusable(error: &CheckError) -> Answer {
        let why = error.to_string();
        match error {
            CheckError::Import(_) => Answer::Unsupported(why),
            CheckError::TooManyComparisons { .. } => Answer::error(ProductErrorKind::Limit, why),
            _ => Answer::Failure(why),
        }
    }
}
