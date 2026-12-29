//! The desktop test kit: opens Explorer windows on temporary folders, and only touches those.
#![forbid(unsafe_code)]

#[cfg(all(windows, feature = "desktop"))]
pub mod kit;

/// Whether `folder` is `root` or inside it. Tests may only act on windows where this holds.
#[must_use]
pub fn is_inside(root: &str, folder: &str) -> bool {
    let (root, folder) = (root.to_lowercase(), folder.to_lowercase());
    let root = root.trim_end_matches('\\');
    !root.is_empty()
        && !folder.split('\\').any(|part| part == "..")
        && folder
            .strip_prefix(root)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

#[cfg(test)]
mod tests {
    use super::is_inside;

    const ROOT: &str = r"D:\Temp\tabnest-test-1";

    #[test]
    fn a_test_folder_and_its_subfolders_are_ours() {
        assert!(is_inside(ROOT, ROOT));
        assert!(is_inside(ROOT, r"d:\temp\TABNEST-test-1\a"));
    }

    #[test]
    fn everything_else_is_someone_elses() {
        for folder in [
            r"D:\Temp",
            r"D:\Temp\tabnest-test-10",
            r"D:\Temp\tabnest-test-1\..\private",
            r"D:\Photos",
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            "",
        ] {
            assert!(!is_inside(ROOT, folder), "{folder}");
        }
        assert!(!is_inside("", r"D:\Photos"));
    }
}
