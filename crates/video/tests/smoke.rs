//! Records a short synthetic video and checks the file with ffprobe when it
//! is installed.

use std::time::Instant;

fn time_get() -> i64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as i64
}

#[test]
fn records_mp4() {
    if !renet_video::AVAILABLE {
        return;
    }
    renet_video::init();
    let dir = std::env::temp_dir().join(format!("renet-video-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("smoke.mp4");
    let (w, h) = (320u32, 240u32);
    assert!(renet_video::start(renet_video::Params {
        path: path.to_string_lossy().into_owned(),
        width: w as i32,
        height: h as i32,
        local_start_time: 0,
        fps: 60,
        has_audio: true,
        mixing_rate: 48000,
        preset: 0,
        crf: 18,
        time_get,
        time_freq: 1_000_000_000,
    }));
    let mut phase = 0f32;
    for f in 0..62u32 {
        renet_video::with_current(|v| {
            v.next_video_frame();
            v.next_audio_frame_timeline(&mut |out, frames| {
                for i in 0..frames as usize {
                    let s = (phase.sin() * 8000.0) as i16;
                    phase += 440.0 * std::f32::consts::TAU / 48000.0;
                    out[i * 2] = s;
                    out[i * 2 + 1] = s;
                }
            });
            v.next_video_frame_thread(|| {
                let mut data = vec![0u8; (w * h * 4) as usize];
                for (i, px) in data.chunks_mut(4).enumerate() {
                    px[0] = (f * 4) as u8;
                    px[1] = (i % w as usize) as u8;
                    px[2] = 128;
                    px[3] = 255;
                }
                Some((w, h, data))
            });
        });
    }
    renet_video::stop();
    assert!(!renet_video::is_current());
    let size = std::fs::metadata(&path).unwrap().len();
    assert!(size > 1000, "{size}");
    if let Ok(out) = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,nb_frames,width,height,sample_rate",
            "-of",
            "csv=p=0",
        ])
        .arg(&path)
        .output()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        eprintln!("{s}");
        assert!(s.contains("h264,320,240,61"), "{s}");
        assert!(s.contains("aac,48000"), "{s}");
    }
}
