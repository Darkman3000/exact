//! Bundled video playback, controls and row retirement on AppKit.
use super::exercise_list_fixture;

list_window_tests! {
    "Video",
    include_str!("video.contract"),
    include_str!("VideoWindow.swift");
    worker list_video_on_appkit => "plays and retires bundled video in a worker list",
    main list_video_on_main => "plays and retires bundled video with the worker disabled",
}

list_window_tests! {
    "VideoControls",
    include_str!("video_controls.contract"),
    include_str!("VideoControlsWindow.swift");
    worker video_controls_on_appkit =>
        "shows, toggles and retires AVKit playback controls on bundled video",
}
