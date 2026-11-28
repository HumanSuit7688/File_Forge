use super::*;
use crate::{domain::Status, queue::Queue};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn progress_uses_ffmpeg_time_and_reserves_completion_for_validated_output() {
    assert_eq!(
        measured_progress("out_time_us=1000000", Some(4000)),
        Some(25)
    );
    assert_eq!(
        measured_progress("out_time_us=5000000", Some(4000)),
        Some(99)
    );
    assert_eq!(measured_progress("out_time_us=-1000", Some(4000)), None);
    assert_eq!(measured_progress("out_time_us=1000000", None), None);
    assert!(!Container::Webm.accepts_video("h264"));
    assert!(!Container::Mp4.accepts_audio("opus"));
}

fn run_engine(engine: &Engine, args: &[OsString]) {
    let (code, output) =
        process::run(&engine.ffmpeg, args, &engine::ENGINE_LIMITS, &|| false).unwrap();
    assert_eq!(code, 0, "{output}");
}

fn request(action: Action, audio_track: Option<u32>) -> Request {
    Request {
        input: 1,
        action,
        audio_track,
        start_ms: 0,
        end_ms: None,
        use_saved_directory: false,
    }
}

#[tokio::test]
#[ignore = "requires the verified FFmpeg and ffprobe Windows binaries"]
async fn converts_real_media_and_cancels_the_only_running_heavy_job() {
    let executable = std::env::var_os("FILEFORGE_TEST_FFMPEG").expect("set FILEFORGE_TEST_FFMPEG");
    let engine = Engine::from_path(Path::new(&executable)).unwrap();
    let (version, _, caps) = engine.describe().unwrap();
    assert!(!version.is_empty());
    assert!(
        caps.video
            .iter()
            .any(|p| p.container == Container::Mp4 && p.codec == VideoCodec::H264),
        "missing video capabilities"
    );
    assert_eq!(caps.audio.len(), 5);
    assert_eq!(caps.remux.len(), 5);

    let temp = tempfile::tempdir().unwrap();
    let dir = filesystem::directory(temp.path()).unwrap();
    let source = dir.join("Кадры & звук.mkv");
    let params = [
        "-v",
        "error",
        "-nostdin",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x480:rate=24:duration=2.4",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=330:duration=2.4",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=660:duration=2.4",
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:a",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-threads:v",
        "2",
        "-c:a",
        "aac",
        "-metadata:s:a:1",
        "language=rus",
    ];
    let mut args: Vec<_> = params.into_iter().map(OsString::from).collect();
    args.push(source.clone().into());
    run_engine(&engine, &args);
    let original = fs::read(&source).unwrap();
    let storage = Storage::open(&dir.join("queue.sqlite3")).unwrap();
    Engine::set(&storage, Some(&engine.ffmpeg)).unwrap();
    let metadata = inspect(&storage, &source).unwrap();
    assert_eq!(metadata.audio.len(), 2);
    assert_eq!(metadata.audio[1].language.as_deref(), Some("rus"));
    let track = Some(metadata.audio[1].index);

    for container in [
        Container::Mp3,
        Container::Wav,
        Container::Flac,
        Container::Ogg,
        Container::Aac,
    ] {
        let mut input = request(
            Action::Audio {
                container,
                audio_kbps: 128,
            },
            track,
        );
        input.start_ms = 250;
        input.end_ms = Some(1500);
        let work = plan(&storage, &source, input).unwrap();
        let mut progress = Vec::new();
        let result = prepare(&work, &|| false, &mut |value| progress.push(value))
            .unwrap()
            .publish(&work)
            .unwrap();
        let probe = inspect(&storage, &result.path).unwrap();
        assert_eq!(probe.audio[0].codec, container.audio_codec());
        assert!(probe.video.is_none());
        assert!(progress.iter().all(|value| *value > 0 && *value < 100));
        run_engine(
            &engine,
            &[
                "-v".into(),
                "error".into(),
                "-i".into(),
                result.path.into(),
                "-f".into(),
                "null".into(),
                "-".into(),
            ],
        );
    }

    for (container, codec) in [
        (Container::Mp4, VideoCodec::H264),
        (Container::Mkv, VideoCodec::Hevc),
        (Container::Mov, VideoCodec::H264),
        (Container::Avi, VideoCodec::Mpeg4),
        (Container::Webm, VideoCodec::Vp9),
    ] {
        let work = plan(
            &storage,
            &source,
            request(
                Action::Video {
                    container,
                    codec,
                    height: Some(360),
                    fps: Some(30),
                    video_kbps: 1200,
                    audio_kbps: 128,
                },
                track,
            ),
        )
        .unwrap();
        let result = prepare(&work, &|| false, &mut |_| {})
            .unwrap()
            .publish(&work)
            .unwrap();
        let probe = inspect(&storage, &result.path).unwrap();
        let video = probe.video.unwrap();
        assert_eq!((video.width, video.height), (480, 360));
        assert_eq!(video.codec, codec.codec());
        assert!(video.fps.is_some_and(|fps| (fps - 30.0).abs() < 0.1));
        assert_eq!(probe.audio[0].codec, container.audio_codec());
        run_engine(
            &engine,
            &[
                "-v".into(),
                "error".into(),
                "-i".into(),
                result.path.into(),
                "-f".into(),
                "null".into(),
                "-".into(),
            ],
        );
    }
    let work = plan(
        &storage,
        &source,
        request(
            Action::Remux {
                container: Container::Mp4,
            },
            track,
        ),
    )
    .unwrap();
    let out = prepare(&work, &|| false, &mut |_| {})
        .unwrap()
        .publish(&work)
        .unwrap();
    assert_eq!(
        inspect(&storage, &out.path).unwrap().video.unwrap().codec,
        "h264"
    );
    assert!(plan(
        &storage,
        &source,
        request(
            Action::Remux {
                container: Container::Webm
            },
            track
        )
    )
    .is_err());
    assert_eq!(fs::read(&source).unwrap(), original);
    let false_mp4 = dir.join("not-video.mp4");
    fs::write(&false_mp4, b"#EXTM3U\nhttps://127.0.0.1:9/forbidden.ts").unwrap();
    assert!(inspect(&storage, &false_mp4).is_err());

    let long = dir.join("Длинный источник.mkv");
    run_engine(
        &engine,
        &[
            "-v".into(),
            "error".into(),
            "-stream_loop".into(),
            "38".into(),
            "-i".into(),
            source.into(),
            "-t".into(),
            "90".into(),
            "-map".into(),
            "0:v".into(),
            "-c".into(),
            "copy".into(),
            long.clone().into(),
        ],
    );
    let out = dir.join("cancelled-output");
    fs::create_dir(&out).unwrap();
    let work = || {
        let mut task = plan(
            &storage,
            &long,
            request(
                Action::Video {
                    container: Container::Mkv,
                    codec: VideoCodec::Hevc,
                    height: None,
                    fps: Some(60),
                    video_kbps: 3500,
                    audio_kbps: 128,
                },
                None,
            ),
        )
        .unwrap();
        task.destination = out.clone();
        task
    };
    let first = work();
    let second = work();
    let queue = Queue::new(storage);
    let sink = Arc::new(|_: &crate::domain::Snapshot| {});
    let active = queue.submit_media(first, sink.clone()).unwrap();
    let waiting = queue.submit_media(second, sink.clone()).unwrap();
    tokio::time::timeout(Duration::from_secs(25), async {
        loop {
            let snap = queue.snapshot();
            let job = snap.jobs.iter().find(|job| job.id == active).unwrap();
            if job.progress.is_some() && job.status == Status::Running {
                assert_eq!(
                    snap.jobs
                        .iter()
                        .find(|job| job.id == waiting)
                        .unwrap()
                        .status,
                    Status::Queued
                );
                break;
            }
            assert!(job.status.active(), "{:?}", job.error);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    queue.cancel(waiting, sink.clone()).unwrap();
    queue.cancel(active, sink).unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while queue.snapshot().jobs.iter().any(|job| job.status.active()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert!(queue
        .snapshot()
        .jobs
        .iter()
        .all(|job| job.status == Status::Cancelled));
    assert_eq!(fs::read_dir(out).unwrap().count(), 0);
}
