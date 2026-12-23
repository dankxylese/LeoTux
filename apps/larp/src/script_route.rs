//! Tests first (s36 L4a): the read-only route recorder's switch and CSV writer.

#[cfg(test)]
mod tests {
    use super::route_path_from;
    use std::ffi::OsStr;
    use std::path::PathBuf;

    #[test]
    fn the_route_recorder_path_is_unset_by_default() {
        assert_eq!(route_path_from(None), None);
        assert_eq!(route_path_from(Some(OsStr::new(""))), None);
        assert_eq!(route_path_from(Some(OsStr::new("   "))), None);
        assert_eq!(route_path_from(Some(OsStr::new("\"\""))), None);
    }

    #[test]
    fn the_route_recorder_path_is_the_value_given() {
        assert_eq!(
            route_path_from(Some(OsStr::new("/runs/route.csv"))),
            Some(PathBuf::from("/runs/route.csv"))
        );
        assert_eq!(
            route_path_from(Some(OsStr::new(" \"C:\\runs\\route.csv\" "))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
    }
}
