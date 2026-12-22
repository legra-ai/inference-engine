//! IRIs of the metadata terms.
macro_rules! terms {
    ($($module:ident $ns:literal { $($name:ident = $local:literal),* $(,)? })*) => {
        $(pub(in crate::cli) mod $module {
            $(pub const $name: ::oxrdf::NamedNodeRef<'static> =
                ::oxrdf::NamedNodeRef::new_unchecked(concat!($ns, $local));)*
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
        DOWNLOAD_URL = "downloadURL", MEDIA_TYPE = "mediaType",
    }
    dcterms "http://purl.org/dc/terms/" {
        MODIFIED = "modified", SOURCE = "source", TITLE = "title",
    }
    spdx "http://spdx.org/rdf/terms#" {
        ALGORITHM = "algorithm", CHECKSUM = "checksum", CHECKSUM_CLASS = "Checksum",
        CHECKSUM_VALUE = "checksumValue", SHA256 = "checksumAlgorithm_sha256",
    }
    sh "http://www.w3.org/ns/shacl#" {
        CONFORMS = "conforms", DATATYPE_CONSTRAINT_COMPONENT = "DatatypeConstraintComponent",
        FOCUS_NODE = "focusNode", RESULT = "result", RESULT_MESSAGE = "resultMessage",
        RESULT_PATH = "resultPath", RESULT_SEVERITY = "resultSeverity",
        SOURCE_CONSTRAINT = "sourceConstraint",
        SOURCE_CONSTRAINT_COMPONENT = "sourceConstraintComponent",
        VALIDATION_REPORT = "ValidationReport", VALIDATION_RESULT = "ValidationResult",
        VALUE = "value", VIOLATION = "Violation", WARNING = "Warning",
    }
    constraint "urn:inference-engine:constraint:" {
        VALUE_IN_DATATYPE = "ValueInDatatype",
        DATATYPE_IS_NO_VALUE = "DatatypeIsNoValue",
        DATATYPE_INCLUSION = "DatatypeInclusion",
        COMMON_VALUE = "CommonValue",
        STATED_DIFFERENT = "StatedDifferent",
        DIFFERENT_VALUES = "DifferentValues",
        FIXED_MEANING = "FixedMeaning",
        RESOLVABLE_CONTRADICTION = "ResolvableContradiction",
        IRREFLEXIVE_PROPERTY = "IrreflexiveProperty",
        ASYMMETRIC_PROPERTY = "AsymmetricProperty",
        DISJOINT_PROPERTIES = "DisjointProperties",
        DISJOINT_CLASSES = "DisjointClasses",
        COMPLEMENT_CLASSES = "ComplementClasses",
        NO_MEMBER = "NoMember",
        NEGATIVE_ASSERTION = "NegativeAssertion",
        MAXIMUM_CARDINALITY = "MaximumCardinality",
        CHECKABLE_LITERAL = "CheckableLiteral",
        NO_PERSONAL_DATA = "NoPersonalData",
    }
}
