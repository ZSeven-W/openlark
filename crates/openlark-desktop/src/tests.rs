use super::*;

#[test]
fn the_window_icon_can_be_decoded() {
    assert!(window_icon().is_some());
}

#[test]
fn data_is_kept_in_the_home_directory_by_default() {
    let home = std::env::home_dir().expect("a home directory");
    assert_eq!(default_data_dir(), Some(home.join(".openlark")));
}
