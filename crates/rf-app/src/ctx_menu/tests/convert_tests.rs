use super::{archive_convert_targets, convert_options, convert_sides};

#[test]
fn archives_are_offered_the_other_archive_formats() {
    use rf_archive::Format;
    use std::path::PathBuf;
    let p = |s: &str| PathBuf::from(s);
    assert_eq!(archive_convert_targets(&[p("a.zip")]), [Format::SevenZ, Format::TarZst]);
    assert_eq!(archive_convert_targets(&[p("a.RAR"), p("b.tar.gz")]), [Format::Zip, Format::SevenZ, Format::TarZst]);
    assert_eq!(archive_convert_targets(&[p("a.zip"), p("b.7z")]), [Format::Zip, Format::SevenZ, Format::TarZst], "a mixed selection");
    assert!(archive_convert_targets(&[p("a.zip"), p("b.txt")]).is_empty(), "not all archives");
    assert!(archive_convert_targets(&[]).is_empty());
}

#[test]
fn the_options_rows_stand_for_a_quality_and_a_longest_side() {
    use rf_convert::PictureFormat as F;
    let plain = convert_options(F::Png, 3, 0, 0, 0);
    assert_eq!((plain.quality, plain.max_side), (90, None), "the rows as the dialog opens: what a plain click does");
    assert_eq!(plain, rf_convert::PictureOptions::default());
    let small = convert_options(F::Png, 0, 3, 0, 0);
    assert_eq!((small.quality, small.max_side), (60, Some(1920)));
    assert_eq!(convert_options(F::Png, 5, 5, 0, 0).max_side, Some(800));
    // an ICO is offered only the sizes an icon file can hold, never 4000 (issue 2947)
    assert_eq!(convert_sides(F::Ico), [256, 128, 64, 48, 32, 24, 16]);
    assert_eq!(convert_options(F::Ico, 3, 1, 0, 0).max_side, Some(256));
    assert_eq!(convert_options(F::Ico, 3, 7, 0, 0).max_side, Some(16));
    // (a row out of range: the usual quality, the picture's own size, no notes)
    let odd = convert_options(F::Png, 99, 99, 99, 0);
    assert_eq!((odd.quality, odd.max_side, odd.metadata), (90, None, rf_convert::Metadata::Remove));
    // the notes and the frames
    assert_eq!(convert_options(F::Png, 3, 0, 1, 0).metadata, rf_convert::Metadata::KeepWithoutLocation);
    assert_eq!(convert_options(F::Png, 3, 0, 2, 1).metadata, rf_convert::Metadata::Keep);
    assert!(convert_options(F::Png, 3, 0, 0, 1).first_frame_only && !convert_options(F::Png, 3, 0, 0, 0).first_frame_only);
}
