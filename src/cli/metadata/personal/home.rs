//! Home folders, the one notion of an account folder that both the detector and
//! the base IRIs of inputs use.

/// The home folder at the start of a path from the root: `/Users/<x>`,
/// `/home/<x>`, `/root`, or `<drive>:\Users\<x>`.
pub(in crate::cli) struct HomeFolder;
impl HomeFolder {
    /// How many of `names`, the segments below the root, make up a home folder,
    /// if they start with one. `on_drive` tells that the root is a Windows drive.
    pub fn length(names: &[&str], on_drive: bool) -> Option<usize> {
        let named = |index: usize| names.get(index).is_some_and(|name| !name.is_empty());
        let first = *names.first()?;
        let account = match on_drive {
            true => first.eq_ignore_ascii_case("users"),
            false => first == "Users" || first == "home",
        };
        if account && named(1) {
            return Some(2);
        }
        (!on_drive && first == "root").then_some(1)
    }
}
