//! test-first: route playback switch path policy (tests only).
#[cfg(test)]
mod tests {
    use super::route_play_path_from;
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_route_play_path_is_unset_by_default() {
        assert_eq!(route_play_path_from(None), None);
        assert_eq!(route_play_path_from(Some(OsStr::new(""))), None);
        assert_eq!(route_play_path_from(Some(OsStr::new("   "))), None);
        assert_eq!(route_play_path_from(Some(OsStr::new("\"\""))), None);
    }

    #[test]
    fn the_route_play_path_is_the_value_given() {
        assert_eq!(
            route_play_path_from(Some(OsStr::new("C:\\runs\\route.csv"))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
        assert_eq!(
            route_play_path_from(Some(OsStr::new(" \"C:\\runs\\route.csv\" "))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
    }

    #[test]
    fn the_route_play_refuses_a_relative_or_in_repo_path() {
        assert_eq!(route_play_path_from(Some(OsStr::new("route.csv"))), None);
        assert_eq!(route_play_path_from(Some(OsStr::new("..\\route.csv"))), None);
        let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("route.csv");
        assert_eq!(route_play_path_from(Some(inside.as_os_str())), None);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("route.csv");
        assert_eq!(route_play_path_from(Some(root.as_os_str())), None);
    }
}
