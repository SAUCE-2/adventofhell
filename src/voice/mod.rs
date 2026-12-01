pub mod monitor;
pub mod segmenter;
pub mod stt;

/// The live voice path on real speech: 20 ms ticks through the segmenter with the production
/// limits, then Whisper on each segment. Needs a model and a 16 kHz mono WAV:
/// `STT_TEST_MODEL=models/ggml-large-v3-turbo-q5_0.bin STT_TEST_WAV=models/jfk.wav cargo test real_speech -- --ignored --nocapture`
#[cfg(test)]
mod tests {
    use super::segmenter::{Limits, Segmenter};

    #[tokio::test]
    #[ignore]
    async fn real_speech_is_segmented_and_transcribed() {
        let wav = std::fs::read(std::env::var("STT_TEST_WAV").unwrap()).unwrap();
        let pcm: Vec<i16> = wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        let mut seg = Segmenter::new(Limits::default());
        let mut segments = Vec::new();
        for tick in pcm.chunks(320) {
            segments.extend(seg.tick(&[(1u8, tick)]));
        }
        for _ in 0..60 {
            segments.extend(seg.tick(&[])); // they stop sending
        }
        let stt = super::stt::Stt::load(&std::env::var("STT_TEST_MODEL").unwrap()).unwrap();
        let mut heard = Vec::new();
        for (_, audio) in segments {
            let secs = audio.len() as f32 / 16_000.0;
            let text = super::clean_transcript(&stt.transcribe(audio).await.unwrap());
            println!("{secs:.1}s: {text}");
            heard.push(text);
        }
        let all = heard.join(" ").to_lowercase();
        assert!(!heard.is_empty(), "the speech made a segment");
        assert!(
            all.contains("ask not what your country can do for you"),
            "{all}"
        );
    }
}

/// Whisper's transcript on one line, keeping sound markers like `*laughs*` or `(laughing)`.
/// Empty when no words were said, only markers like `[BLANK_AUDIO]` or `(music)` and punctuation.
pub fn clean_transcript(text: &str) -> String {
    if !words_outside_markers(text) {
        return String::new();
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether anything outside `[...]`, `(...)` and `*...*` is a letter or digit.
fn words_outside_markers(text: &str) -> bool {
    let mut close: Option<char> = None;
    for c in text.chars() {
        match (close, c) {
            (Some(end), c) if c == end => close = None,
            (Some(_), _) => {}
            (None, '[') => close = Some(']'),
            (None, '(') => close = Some(')'),
            (None, '*') => close = Some('*'),
            (None, c) if c.is_alphanumeric() => return true,
            (None, _) => {}
        }
    }
    false
}

#[cfg(test)]
mod transcript_tests {
    use super::clean_transcript;

    #[test]
    fn transcripts_without_words_are_dropped() {
        assert_eq!(clean_transcript(" [BLANK_AUDIO] "), "");
        assert_eq!(clean_transcript("(music) ..."), "");
        assert_eq!(clean_transcript("*laughs* [noise]"), "");
    }

    #[test]
    fn transcripts_keep_the_sounds_said_with_words() {
        assert_eq!(
            clean_transcript(" *laughs*  jingle  bells (laughing) "),
            "*laughs* jingle bells (laughing)"
        );
        assert_eq!(clean_transcript("Hello there."), "Hello there.");
        assert_eq!(clean_transcript("unclosed [bracket"), "unclosed [bracket");
    }
}
