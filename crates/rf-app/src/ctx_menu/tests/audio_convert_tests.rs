use super::{audio_convert_targets, audio_options};
use rf_convert::AudioFormat;
use std::path::PathBuf;

#[test]
fn audio_selections_are_offered_the_other_audio_formats() {
    let p = |s: &str| PathBuf::from(s);
    assert_eq!(audio_convert_targets(&[p("a.WAV"), p("b.wav")]), [AudioFormat::Mp3, AudioFormat::Flac, AudioFormat::M4a]);
    assert_eq!(audio_convert_targets(&[p("a.opus")]), AudioFormat::ALL);
    assert!(audio_convert_targets(&[p("a.mp3"), p("b.png")]).is_empty());
    assert!(audio_convert_targets(&[]).is_empty());
}

#[test]
fn the_audio_options_rows_stand_for_options() {
    assert_eq!(audio_options(3, 0, 0, 0, 0), rf_convert::AudioOptions::default(), "the rows as the dialog opens: what a plain click does");
    let o = audio_options(1, 2, 2, 2, 1);
    assert_eq!((o.bitrate_kbps, o.sample_rate, o.channels, o.bits, o.keep_tags), (128, Some(44_100), Some(1), Some(24), false));
    assert_eq!(audio_options(99, 99, 99, 99, 99).bitrate_kbps, 192);
}
