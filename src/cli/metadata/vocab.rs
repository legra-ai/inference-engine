//! IRIs of the metadata terms.
macro_rules! terms {
    ($($module:ident $ns:literal { $($name:ident = $local:literal),* $(,)? })*) => {
        $(pub(in crate::cli) mod $module {
            use crate::cli::rdf::NamedNode;
            $(pub const $name: NamedNode = NamedNode::known(concat!($ns, $local));)*
        })*
    };
}
terms! {
    raw "https://ekgf.org/ontology/raw#" {
        NAMESPACE = "", FILE = "File", SOURCE = "Source", FILE_NAME = "fileName",
        GIT_REPOSITORY = "gitRepository", GIT_COMMIT = "gitCommit", GIT_PATH = "gitPath",
        GIT_BLOB = "gitBlob", GIT_MODIFIED = "gitModified",
    }
    prov "http://www.w3.org/ns/prov#" {
        ACTIVITY = "Activity", ASSOCIATION = "Association", ENTITY = "Entity",
        LOCATION = "Location", PLAN = "Plan", SOFTWARE_AGENT = "SoftwareAgent", AGENT = "agent",
        AT_LOCATION = "atLocation", ENDED_AT_TIME = "endedAtTime", HAD_PLAN = "hadPlan",
        QUALIFIED_ASSOCIATION = "qualifiedAssociation", STARTED_AT_TIME = "startedAtTime",
        USED = "used", WAS_ASSOCIATED_WITH = "wasAssociatedWith",
        WAS_DERIVED_FROM = "wasDerivedFrom", WAS_GENERATED_BY = "wasGeneratedBy",
        WAS_INFORMED_BY = "wasInformedBy",
    }
    dcat "http://www.w3.org/ns/dcat#" {
        BYTE_SIZE = "byteSize", DATASET = "Dataset", DISTRIBUTION = "Distribution",
        DOWNLOAD_URL = "downloadURL", HAS_DISTRIBUTION = "distribution", MEDIA_TYPE = "mediaType",
    }
    dqv "http://www.w3.org/ns/dqv#" {
        HAS_QUALITY_METADATA = "hasQualityMetadata", QUALITY_METADATA = "QualityMetadata",
    }
    dcterms "http://purl.org/dc/terms/" {
        MODIFIED = "modified", SOURCE = "source", TITLE = "title",
    }
    spdx "http://spdx.org/rdf/terms#" {
        ALGORITHM = "algorithm", CHECKSUM = "checksum", CHECKSUM_CLASS = "Checksum",
        CHECKSUM_VALUE = "checksumValue", SHA256 = "checksumAlgorithm_sha256",
    }
    sh "http://www.w3.org/ns/shacl#" {
        CONFORMANCE_DISALLOWS = "conformanceDisallows", CONFORMS = "conforms",
        DATATYPE_CONSTRAINT_COMPONENT = "DatatypeConstraintComponent",
        FOCUS_NODE = "focusNode", INFO = "Info", RESULT = "result", RESULT_MESSAGE = "resultMessage",
        RESULT_PATH = "resultPath", RESULT_SEVERITY = "resultSeverity",
        SOURCE_CONSTRAINT = "sourceConstraint", SOURCE_SHAPE = "sourceShape",
        SOURCE_CONSTRAINT_COMPONENT = "sourceConstraintComponent",
        VALIDATION_REPORT = "ValidationReport", VALIDATION_RESULT = "ValidationResult",
        VALUE = "value", VIOLATION = "Violation", WARNING = "Warning",
    }
    issue "https://ekgf.org/ontology/data-quality#" {
        VALUE_OUTSIDE_DATATYPE = "ValueOutsideDatatype",
        DATATYPE_USED_AS_VALUE = "DatatypeUsedAsValue",
        FALSE_DATATYPE_INCLUSION = "FalseDatatypeInclusion",
        NO_COMMON_DATATYPE_VALUE = "NoCommonDatatypeValue",
        SAME_AND_DIFFERENT = "SameAndDifferent",
        EQUAL_LITERALS_WITH_DIFFERENT_VALUES = "EqualLiteralsWithDifferentValues",
        EQUAL_TERMS_WITH_FIXED_MEANINGS = "EqualTermsWithFixedMeanings",
        UNRESOLVED_CONTRADICTIONS = "UnresolvedContradictions",
        IRREFLEXIVE_PROPERTY_WITH_SELF = "IrreflexivePropertyWithSelf",
        ASYMMETRIC_PROPERTY_BOTH_WAYS = "AsymmetricPropertyBothWays",
        DISJOINT_PROPERTIES_SHARE_PAIR = "DisjointPropertiesSharePair",
        MEMBER_OF_DISJOINT_CLASSES = "MemberOfDisjointClasses",
        MEMBER_OF_CLASS_AND_COMPLEMENT = "MemberOfClassAndComplement",
        MEMBER_OF_NOTHING = "MemberOfNothing",
        DENIED_STATEMENT_HOLDS = "DeniedStatementHolds",
        VALUE_WHERE_NONE_ALLOWED = "ValueWhereNoneAllowed",
        UNCHECKED_LITERAL = "UncheckedLiteral",
        STATEMENT_WITHOUT_EFFECT = "StatementWithoutEffect",
        UNDECLARED_PERSONAL_DATA = "UndeclaredPersonalData",
    }
}
