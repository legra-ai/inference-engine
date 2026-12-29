//! `SELECT` inside of random queries, and what stands before and after the pattern of a query.
use super::generator::{Element, Generator, Random};
use std::fmt::Write as _;

#[derive(Clone, Debug)]
pub(super) struct Select {
    pub is_distinct: bool,
    /// `None` for `*`.
    pub variables: Option<Vec<String>>,
    pub values: Vec<(String, String)>,
    pub group: Vec<Element>,
    /// What follows the pattern.
    pub tail: String,
}
impl Generator<'_> {
    pub fn select(&mut self, depth: usize) -> Element {
        let group = self.group(depth - 1);
        // "eval( D(G), Project(A, vars), μctx ) = Project( eval(D(G), A, μctx), vars )" (SPARQL
        // 1.2, 18.6.2). So an `EXISTS` gives its values also to variables that are not projected.
        // The other engine gives them to the others only.
        let is_asked = self.is_asked;
        let is_all = !is_asked && self.random.is_one_of(3);
        let mut variables = Vec::new();
        for variable in &self.variables {
            if is_asked || self.random.is_one_of(2) {
                variables.push(variable.clone());
            }
        }
        let mut select = Select {
            is_distinct: self.random.is_one_of(2),
            variables: None,
            values: Vec::new(),
            group,
            tail: String::new(),
        };
        if is_all {
            return Element::Select(Box::new(select));
        }
        if !is_asked && self.random.is_one_of(3) {
            variables.truncate(2);
            let groups = Groups::new(self.random, variables, &self.variables);
            for value in groups.values {
                let variable = self.next_variable();
                select.values.push((value, variable));
            }
            (select.variables, select.tail) = (Some(groups.keys), groups.tail);
        } else if !is_asked && self.random.is_one_of(3) {
            variables.truncate(2);
            if variables.is_empty() {
                variables.push("?a".to_owned());
            }
            select.tail = self.random.order(&variables);
            select.variables = Some(variables);
        } else {
            if variables.is_empty() || self.random.is_one_of(2) {
                let variable = self.next_variable();
                select.values.push((self.value(), variable));
            }
            select.variables = Some(variables);
        }
        let new = select.values.iter().map(|(_, variable)| variable.clone());
        self.variables.extend(new);
        Element::Select(Box::new(select))
    }
    fn next_variable(&mut self) -> String {
        self.bound += 1;
        format!("?n{}", self.bound - 1)
    }
}
/// Groups by some variables.
pub(super) struct Groups {
    pub keys: Vec<String>,
    pub values: Vec<String>,
    pub tail: String,
}
impl Groups {
    pub fn new(random: &mut Random, keys: Vec<String>, all: &[String]) -> Self {
        let mut values = Vec::new();
        for _ in 0..1 + random.below(3) {
            values.push(random.aggregate(all));
        }
        let mut tail = String::new();
        if !keys.is_empty() {
            write!(tail, "GROUP BY {} ", keys.join(" ")).unwrap();
        }
        if random.is_one_of(3) {
            write!(tail, "HAVING({} >= 2) ", random.aggregate(all)).unwrap();
        } else if let Some(given) = random.one_given(all) {
            // Also for a group without solutions.
            write!(tail, "HAVING(COUNT(*) > 1 || {given} = :a) ").unwrap();
        }
        Self { keys, values, tail }
    }
}
impl Random {
    /// How a variable with a value from outside is written in a `HAVING`, where it needs no
    /// aggregate. [`super::generator::Writer::text`] puts the name or the value there.
    pub fn given(name: &str) -> String {
        format!("«{name}»")
    }
    fn one_given(&mut self, all: &[String]) -> Option<String> {
        let given = all.iter().filter(|name| name.starts_with("?t"));
        let given: Vec<_> = given.map(|name| Self::given(name)).collect();
        (!given.is_empty() && self.is_one_of(3)).then(|| self.one(&given))
    }
    fn aggregate(&mut self, all: &[String]) -> String {
        let variable = self.one(all);
        let distinct = self.one(&["", "DISTINCT "]);
        match self.below(8) {
            0 => format!("COUNT({distinct}*)"),
            1 | 2 => format!("COUNT({distinct}{variable})"),
            3 => format!("SUM({distinct}{variable})"),
            4 => format!("SUM({distinct}IF(isNUMERIC({variable}), {variable}, 1))"),
            // The engines differ in how many digits a third has.
            5 => format!("ROUND(AVG({distinct}COALESCE({variable} + 1, 0)) * 100)"),
            // In which order the texts stand is open.
            6 => format!("STRLEN(GROUP_CONCAT({distinct}STR({variable}); SEPARATOR=\"--\"))"),
            // "(Lowest) no value assigned to the variable or expression in this solution." (15.1)
            // So `MAX` has a value if any solution gives it one. The other engine has none then.
            // Both have the same order for strings only.
            _ if self.is_one_of(2) => format!("STRLEN(MIN(STR({variable})))"),
            _ => format!("STRLEN(MAX(COALESCE(STR({variable}), \"\")))"),
        }
    }
    /// An order that decides about each two solutions that differ in these variables, and a
    /// part of them. SPARQL leaves the order of many terms open, so this one is by strings.
    pub fn order(&mut self, variables: &[String]) -> String {
        let mut tail = "ORDER BY".to_owned();
        for v in variables {
            let key = format!(
                "COALESCE(CONCAT(\"i\", STR(IF(isIRI({v}), {v}, 1/0))), CONCAT(\"l\", STR({v})), \
                 CONCAT(\"t\", STR(SUBJECT({v})), \" \", STR(PREDICATE({v})), \" \", \
                 STR(OBJECT({v}))), IF(isBLANK({v}), \"b\", 1/0))"
            );
            let direction = self.one(&["ASC", "DESC"]);
            write!(tail, " {direction}({key})").unwrap();
        }
        match self.below(4) {
            0 => {}
            1 => write!(tail, " OFFSET {}", self.below(3)).unwrap(),
            2 => write!(tail, " LIMIT {}", self.below(4)).unwrap(),
            _ => write!(tail, " LIMIT {} OFFSET {}", self.below(4), self.below(3)).unwrap(),
        }
        tail.push(' ');
        tail
    }
}
