//! Smart shuffle: with Shuffle on, every few songs the queue gets a song
//! Spotify's radio suggests for what is playing and the listener has not
//! liked.
//!
//! Spotify's own Smart Shuffle is made by its servers for its own clients, so
//! Spotifast builds the same idea from what it can reach: the radio of the
//! playing playlist, album or artist (of the playing song when the context
//! has no radio), read through the streaming session. Suggestions are queued
//! on this computer only, behind whatever the listener queued, and wear a
//! sparkle in the queue.

use super::*;

/// Songs of the context that play between one suggestion and the next.
const SMART_SHUFFLE_EVERY: u32 = 3;
/// A radio is asked for again when fewer songs than this are left to offer.
const SMART_SHUFFLE_POOL_LOW: usize = 3;
/// The least time between two radio requests, so a radio with nothing new to
/// offer is not asked on every song.
const SMART_SHUFFLE_RADIO_COOLDOWN: Duration = Duration::from_secs(30);
/// A radio request that has had no answer for this long is given up, so one
/// that was lost does not keep a new one from being asked.
const SMART_SHUFFLE_RADIO_TIMEOUT: Duration = Duration::from_secs(60);

/// A radio asked for and not yet answered.
struct Waiting {
    seed: String,
    /// The context the radio was asked for, to drop an answer that comes
    /// after the listener moved on to another one.
    key: String,
    generation: u64,
}

#[derive(Default)]
pub(super) struct SmartShuffle {
    /// Songs the radio offered that nothing has ruled out yet, in Spotify's
    /// order.
    pool: Vec<Track>,
    /// The playing context the pool belongs to; empty when there is none.
    pool_key: String,
    waiting: Option<Waiting>,
    asked_at: Option<Instant>,
    /// Contexts whose radio failed; the playing song seeds those instead.
    failed: HashSet<String>,
    /// Songs of the context that began since the last suggestion was queued.
    since_suggestion: u32,
    /// Every suggestion made in this run. None is made twice, and the queue
    /// marks these.
    offered: HashSet<String>,
}

/// What the radio is seeded by: the playing playlist, album or artist, or
/// the playing song when the context has no radio (Liked Songs, a radio,
/// Spotify's own mixes) or its radio already failed.
fn radio_seed(context: Option<&str>, song: &str, failed: &HashSet<String>) -> Option<String> {
    let seed = match context {
        Some(context) if util::station_uri(context).is_some() && !failed.contains(context) => {
            context
        }
        _ => song,
    };
    util::station_uri(seed).map(|_| seed.to_string())
}

/// The position in `pool` of the first song worth suggesting: playable,
/// known not to be liked, and neither playing, queued, already suggested
/// nor in the playing context.
fn pick_suggestion(
    pool: &[Track],
    playing: &str,
    offered: &HashSet<String>,
    queued: &[String],
    saved: impl Fn(&str) -> Option<bool>,
    in_context: impl Fn(&str) -> bool,
) -> Option<usize> {
    pool.iter().position(|track| {
        !track.uri.is_empty()
            && !track.is_local
            && track.is_playable != Some(false)
            && track.uri != playing
            && !offered.contains(&track.uri)
            && !queued.contains(&track.uri)
            && saved(&track.uri) == Some(false)
            && !in_context(&track.uri)
    })
}

impl App {
    /// The Shuffle button: off, then shuffle, then Smart shuffle, then off.
    pub(super) fn cycle_shuffle(&mut self) {
        let shuffle = self
            .now_playing()
            .map_or(self.shuffle_wanted, |now| now.shuffle);
        if !shuffle {
            self.end_smart_shuffle();
            self.set_shuffle(true);
        } else if !self.smart_shuffle {
            self.start_smart_shuffle();
        } else {
            self.set_shuffle(false);
        }
    }

    fn start_smart_shuffle(&mut self) {
        self.smart_shuffle = true;
        self.smart = SmartShuffle {
            // The first suggestion comes with the next song.
            since_suggestion: SMART_SHUFFLE_EVERY - 1,
            ..SmartShuffle::default()
        };
        self.session_dirty = true;
        self.toast(gettext(self.locale, "Smart shuffle on"));
        if let Some(now) = self
            .now_playing_live()
            .filter(|now| !now.is_episode && self.smart_shuffle_plays_here(now))
        {
            self.smart.pool_key = self.playing_context_uri().unwrap_or_default();
            self.smart_shuffle_refill(&now.uri);
        }
    }

    /// Plain shuffle off, or off for good: forget the suggestions' state.
    pub(super) fn end_smart_shuffle(&mut self) {
        if self.smart_shuffle {
            self.session_dirty = true;
        }
        self.smart_shuffle = false;
        self.smart = SmartShuffle::default();
    }

    /// Whether the song plays where Smart shuffle can queue for it: on the
    /// built-in player, or on the Soloist this computer runs, whose queue is
    /// written through the Web API.
    fn smart_shuffle_plays_here(&self, now: &NowPlaying) -> bool {
        (now.local && self.queue_locally_reorderable()) || self.targets_own_soloist()
    }

    /// Whether the queue should mark `uri` as a song Smart shuffle added.
    pub fn is_smart_suggestion(&self, uri: &str) -> bool {
        self.smart.offered.contains(uri)
    }

    /// A song began playing here: count it, and queue a suggestion when
    /// three songs of the context have played since the last one.
    pub(super) fn smart_shuffle_song_started(&mut self, now: &NowPlaying) {
        if !self.smart_shuffle
            || !now.shuffle
            || now.is_episode
            || !self.smart_shuffle_plays_here(now)
        {
            return;
        }
        let context = self.playing_context_uri();
        let key = context.clone().unwrap_or_default();
        if self.smart.pool_key != key {
            // Another context: the old radio's songs no longer fit.
            self.smart.pool.clear();
            self.smart.waiting = None;
            self.smart.pool_key = key;
        }
        if !self.smart.offered.contains(&now.uri) {
            self.smart.since_suggestion = self.smart.since_suggestion.saturating_add(1);
        }
        // Songs the listener has liked since they were offered are out.
        let liked: HashSet<String> = self
            .smart
            .pool
            .iter()
            .filter(|track| self.is_saved(&track.uri) == Some(true))
            .map(|track| track.uri.clone())
            .collect();
        self.smart.pool.retain(|track| !liked.contains(&track.uri));
        self.smart_shuffle_refill(&now.uri);
        if self.smart.since_suggestion < SMART_SHUFFLE_EVERY {
            return;
        }
        // A suggestion still waiting in the queue is enough.
        if self
            .manual_queue
            .iter()
            .any(|uri| self.smart.offered.contains(uri))
        {
            return;
        }
        let Some(track) = self.smart_shuffle_pick(&now.uri, context.as_deref()) else {
            return;
        };
        let uri = track.uri.clone();
        let label = track.name.clone();
        if let Some(id) = track.id.clone() {
            self.track_cache.entry(id).or_insert(track);
        }
        self.smart.offered.insert(uri.clone());
        self.smart.since_suggestion = 0;
        self.queue_one(uri, label, false);
    }

    fn smart_shuffle_pick(&mut self, playing: &str, context: Option<&str>) -> Option<Track> {
        let index = pick_suggestion(
            &self.smart.pool,
            playing,
            &self.smart.offered,
            &self.manual_queue,
            |uri| self.is_saved(uri),
            |uri| context.is_some_and(|context| self.context_holds(context, uri)),
        )?;
        Some(self.smart.pool.remove(index))
    }

    /// Whether the loaded rows of the playing playlist hold `uri`. Other
    /// contexts, and rows not loaded yet, are not checked.
    fn context_holds(&self, context: &str, uri: &str) -> bool {
        let Some(id) = context.strip_prefix("spotify:playlist:") else {
            return false;
        };
        self.playlist_pages.get(id).is_some_and(|page| {
            page.items.items.iter().any(|row| {
                row.item
                    .as_ref()
                    .or(row.track.as_ref())
                    .is_some_and(|item| item.uri() == uri)
            })
        })
    }

    /// Asks for the playing context's radio when the pool runs low, unless
    /// one is on its way or was asked for a moment ago.
    fn smart_shuffle_refill(&mut self, song: &str) {
        if self
            .smart
            .asked_at
            .is_some_and(|at| at.elapsed() > SMART_SHUFFLE_RADIO_TIMEOUT)
        {
            self.smart.waiting = None;
        }
        if self.smart.waiting.is_some()
            || self.smart.pool.len() >= SMART_SHUFFLE_POOL_LOW
            || self
                .smart
                .asked_at
                .is_some_and(|at| at.elapsed() < SMART_SHUFFLE_RADIO_COOLDOWN)
        {
            return;
        }
        let context = self.playing_context_uri();
        let Some(seed) = radio_seed(context.as_deref(), song, &self.smart.failed) else {
            return;
        };
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;
        self.smart.asked_at = Some(Instant::now());
        self.smart.waiting = Some(Waiting {
            seed: seed.clone(),
            key: context.unwrap_or_default(),
            generation,
        });
        self.backend.send(Command::Radio { seed, generation });
    }

    /// Takes the answer to Smart shuffle's own radio request. False when the
    /// answer is for something else, such as a radio page.
    pub(super) fn receive_smart_radio(
        &mut self,
        seed: &str,
        generation: u64,
        result: &Result<Vec<Track>, String>,
    ) -> bool {
        let Some(waiting) = self
            .smart
            .waiting
            .take_if(|waiting| waiting.seed == seed && waiting.generation == generation)
        else {
            return false;
        };
        if waiting.key != self.smart.pool_key {
            return true;
        }
        match result {
            Ok(songs) => {
                let mut fresh = Vec::new();
                for track in songs {
                    if track.uri.is_empty()
                        || self.smart.offered.contains(&track.uri)
                        || self.smart.pool.iter().any(|kept| kept.uri == track.uri)
                    {
                        continue;
                    }
                    if let Some(id) = &track.id {
                        self.track_cache
                            .entry(id.clone())
                            .or_insert_with(|| track.clone());
                    }
                    fresh.push(track.clone());
                }
                let uris = fresh.iter().map(|track| track.uri.clone()).collect();
                self.smart.pool.extend(fresh);
                // Which of them are liked arrives a moment later, and the
                // next song's start picks from the answer.
                self.request_contains(uris);
            }
            Err(error) => {
                log::debug!("smart shuffle radio {seed} failed: {error}");
                self.smart.failed.insert(waiting.key);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            ..Track::default()
        }
    }

    fn pick(pool: &[Track], saved: &[(&str, bool)], in_context: &[&str]) -> Option<usize> {
        pick_suggestion(
            pool,
            "spotify:track:playing",
            &HashSet::new(),
            &[],
            |uri| {
                saved
                    .iter()
                    .find(|(known, _)| *known == uri)
                    .map(|(_, v)| *v)
            },
            |uri| in_context.contains(&uri),
        )
    }

    #[test]
    fn the_playing_playlist_seeds_the_radio() {
        let seed = radio_seed(
            Some("spotify:playlist:abc"),
            "spotify:track:xyz",
            &HashSet::new(),
        );
        assert_eq!(seed.as_deref(), Some("spotify:playlist:abc"));
    }

    #[test]
    fn a_context_without_a_radio_is_seeded_by_the_song() {
        for context in [
            Some("spotify:user:me:collection"),
            Some("spotify:station:track:q"),
            None,
        ] {
            let seed = radio_seed(context, "spotify:track:xyz", &HashSet::new());
            assert_eq!(seed.as_deref(), Some("spotify:track:xyz"));
        }
    }

    #[test]
    fn a_context_whose_radio_failed_is_seeded_by_the_song() {
        let failed = HashSet::from(["spotify:playlist:abc".to_string()]);
        let seed = radio_seed(Some("spotify:playlist:abc"), "spotify:track:xyz", &failed);
        assert_eq!(seed.as_deref(), Some("spotify:track:xyz"));
    }

    #[test]
    fn nothing_seeds_a_radio_for_a_local_file() {
        let seed = radio_seed(None, "spotify:local:a:b:c:1", &HashSet::new());
        assert_eq!(seed, None);
    }

    #[test]
    fn only_songs_known_not_to_be_liked_are_suggested() {
        let pool = [song("spotify:track:a"), song("spotify:track:b")];
        // Unknown and liked songs wait or stay out.
        assert_eq!(pick(&pool, &[], &[]), None);
        assert_eq!(pick(&pool, &[("spotify:track:a", true)], &[]), None);
        assert_eq!(
            pick(
                &pool,
                &[("spotify:track:a", true), ("spotify:track:b", false)],
                &[]
            ),
            Some(1)
        );
    }

    #[test]
    fn songs_of_the_context_the_queue_or_a_past_suggestion_are_skipped() {
        let pool = [
            song("spotify:track:in-context"),
            song("spotify:track:queued"),
            song("spotify:track:offered"),
            song("spotify:track:playing"),
            song("spotify:track:fresh"),
        ];
        let saved: Vec<(&str, bool)> = pool.iter().map(|t| (t.uri.as_str(), false)).collect();
        let picked = pick_suggestion(
            &pool,
            "spotify:track:playing",
            &HashSet::from(["spotify:track:offered".to_string()]),
            &["spotify:track:queued".to_string()],
            |uri| {
                saved
                    .iter()
                    .find(|(known, _)| *known == uri)
                    .map(|(_, v)| *v)
            },
            |uri| uri == "spotify:track:in-context",
        );
        assert_eq!(picked, Some(4));
    }

    #[test]
    fn unplayable_and_local_songs_are_skipped() {
        let mut unplayable = song("spotify:track:a");
        unplayable.is_playable = Some(false);
        let mut local = song("spotify:local:a:b:c:1");
        local.is_local = true;
        let pool = [unplayable, local];
        let saved = [("spotify:track:a", false), ("spotify:local:a:b:c:1", false)];
        assert_eq!(pick(&pool, &saved, &[]), None);
    }
}
