//! Videos and pictures of both versions of QLC+.

use qlcrs_core::*;
use qlcrs_qlc::{Library, read_project};

const IT: FunctionId = FunctionId(1);

fn project(order: &str, source: &str) -> String {
    format!(
        "<Workspace><Engine><Function ID=\"1\" Type=\"Video\" Name=\"Clip\">\
         <Speed FadeIn=\"0\" FadeOut=\"0\" Duration=\"3000\"/><RunOrder>{order}</RunOrder>{source}\
         </Function></Engine></Workspace>"
    )
}

fn read(text: &str) -> (Show, qlcrs_qlc::Original) {
    let import = read_project(text, &Library::default()).unwrap();
    assert_eq!(import.skipped, []);
    (import.show, import.original)
}

fn video(show: &Show) -> &Video {
    let FunctionKind::Video(video) = &show.functions[&IT].kind else { panic!("not a video") };
    video
}

#[test]
fn a_video_stays_the_same_in_the_file() {
    let everything = VideoView {
        screen: 1,
        full_screen: true,
        place: Some(VideoPlace { x: -10, y: 20, width: 640, height: 480 }),
        rotation: [0, 180, -90],
        layer: 3,
    };
    let cases = [
        ("SingleShot", "<Source>clip.mp4</Source>", "clip.mp4", false, VideoView::default()),
        (
            "Loop",
            "<Source Screen=\"1\" Fullscreen=\"1\" Geometry=\"-10,20,640,480\" \
             Rotation=\"0,180,-90\" ZIndex=\"3\">http://example.org/live?a=1&amp;b=2</Source>",
            "http://example.org/live?a=1&b=2",
            true,
            everything,
        ),
    ];
    for (order, source, address, loops, view) in cases {
        let (show, original) = read(&project(order, source));
        assert_eq!(*video(&show), Video { source: address.into(), loops, view });
        assert_eq!(show.functions[&IT].speed.duration, 3000);

        // Once more after an edit, because what is not edited stays as it was.
        let mut edited = show.clone();
        edited.functions.get_mut(&IT).unwrap().name = "New name".into();
        let file = original.write(&edited);
        assert!(file.contains("New name") && file.contains(source), "{file}");
        assert_eq!(read(&file).0, edited);
    }
}

#[test]
fn a_broken_view_does_no_harm() {
    let source = "<Source Screen=\"-1\" Fullscreen=\"yes\" Geometry=\"1,2,0,0\" Rotation=\"1,2\" \
                  ZIndex=\"x\">a.png</Source>";
    let (show, _) = read(&project("PingPong", source));
    let expected = Video { source: "a.png".into(), loops: false, view: VideoView::default() };
    assert_eq!(*video(&show), expected);
    assert!(video(&show).is_picture());
}

/// A file next to the project is found from another folder, and the address of a stream stays.
#[test]
fn a_video_is_found_from_another_folder() {
    let sources = [("clip.mp4", "/shows/old/clip.mp4"), ("http://a.b/c.mp4", "http://a.b/c.mp4")];
    for (before, after) in sources {
        let (show, mut original) = read(&project("Loop", &format!("<Source>{before}</Source>")));
        original.leave(std::path::Path::new("/shows/old"));
        assert_eq!(video(&read(&original.write(&show)).0).source, after);
    }
}
