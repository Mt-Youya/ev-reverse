use super::*;

#[test]
fn nvenc_uses_lossless_options() {
    let args = Encoder::Nvenc.args();
    assert!(args.windows(2).any(|pair| pair == ["-c:v", "h264_nvenc"]));
    assert!(args.windows(2).any(|pair| pair == ["-preset", "lossless"]));
    assert!(args.windows(2).any(|pair| pair == ["-qp", "0"]));
}

#[test]
fn cpu_fallback_stays_lossless() {
    let args = Encoder::X264.args();
    assert!(args.windows(2).any(|pair| pair == ["-c:v", "libx264"]));
    assert!(args.windows(2).any(|pair| pair == ["-crf", "0"]));
}

#[test]
#[ignore = "requires EVMEDIA_MUX_WORK with lesson.ts and evc-video.mkv"]
fn overlapping_audio_timestamps_can_be_muxed_and_decoded() -> Result<()> {
    let source = PathBuf::from(std::env::var_os("EVMEDIA_MUX_WORK").context("sample work")?);
    let work = std::env::temp_dir().join(format!("evmedia-mux-{}", std::process::id()));
    fs::create_dir_all(&work)?;
    let options = Options {
        output: work.join("recovered.mp4"),
        work: work.clone(),
        cache: None,
        jobs: 1,
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let log = fs::File::create(work.join("evc-media.log"))?;
    mux_repaired_video(
        &source.join("evc-video.mkv"),
        &source.join("lesson.ts"),
        &options.output,
        &options,
        log,
    )?;
    let result = Command::new(&options.ffmpeg)
        .args(["-v", "error", "-xerror", "-i"])
        .arg(&options.output)
        .args(["-map", "0:a:0", "-f", "null", "-"])
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    fs::remove_file(&options.output)?;
    fs::remove_file(work.join("evc-media.log"))?;
    fs::remove_dir(work)?;
    Ok(())
}
