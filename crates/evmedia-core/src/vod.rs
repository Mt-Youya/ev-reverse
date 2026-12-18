//! VOD playlist validation against the parsed M3U8 membership in `evmedia_codec::vod`.

use anyhow::Result;

pub use evmedia_codec::vod::Vod;

pub fn validate_batch(vod: &Vod, offset: usize, list: &crate::playlist::Playlist) -> Result<()> {
    let ordered = list.ordered()?;
    vod.validate_ordered(offset, &ordered)
}
