// Typed bridge to the Rust backend.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Track {
  id: number;
  source: "local" | "soundcloud" | "jamendo";
  path: string | null;
  title: string;
  artist: string | null;
  artistId: number | null;
  album: string | null;
  albumId: number | null;
  genre: string | null;
  year: number | null;
  trackNo: number | null;
  duration: number;
  bitrate: number | null;
  artwork: string | null;
  addedAt: number;
  playCount: number;
  lastPlayed: number | null;
  favourite: boolean;
  scUrn: string | null;
  scPermalink: string | null;
  scLicense: string | null;
  scAccess: string | null;
  scUser: string | null;
  scUserUrl: string | null;
  /** Measured in the background; null until then. */
  bpm?: number | null;
  cutoff?: number | null;
}

/** A recommendation and why it is there. */
export interface Pick { track: Track; reason: string }
export interface SpeedPicks { speed: number; picks: Pick[] }
export interface DuplicateGroup { identical: boolean; tracks: Track[] }
export interface TrackDetails { title: string | null; artist: string | null; album: string | null; genre: string | null; year: number | null }
export interface FixCandidate { track: Track; problems: ("name" | "artist" | "genre" | "cover")[]; tidy: TrackDetails }
export interface FixMatch { details: TrackDetails; confidence: number; cover: string | null; sourceUrl: string }

export interface TrackQuery {
  search?: string;
  artistId?: number;
  albumId?: number;
  genre?: string;
  minDuration?: number;
  maxDuration?: number;
  favouritesOnly?: boolean;
  source?: string;
  sort?: "title" | "artist" | "album" | "added" | "duration" | "plays" | "recent" | "genre";
  desc?: boolean;
  offset?: number;
  limit?: number;
}

export interface Stats { tracks: number; artists: number; albums: number; duration: number; folders: number; favourites: number; playlists: number }
export interface Playlist { id: number; name: string; description: string | null; pinned: boolean; trackCount: number; duration: number; artworks: string[]; updatedAt: number; rules: import("../components/SmartPlaylist").Rules | null }
export interface PlaylistEntry { entryId: number; position: number; track: Track }
export interface Artist { id: number; name: string; trackCount: number; artwork: string | null }
export interface Album { id: number; title: string; artist: string | null; year: number | null; artwork: string | null; trackCount: number }
export interface Genre { genre: string; count: number }
export interface Folder { id: number; path: string; addedAt: number; lastScan: number | null; trackCount: number }
export interface HistoryEntry { id: number; playedAt: number; seconds: number; speed: number; track: Track }
export interface HomeData {
  recentlyPlayed: Track[]; mostPlayed: Track[]; recentlyAdded: Track[]; recommended: Pick[]; forSpeed: SpeedPicks | null; favourites: Track[]; playlists: Playlist[]; stats: Stats;
}
export interface ScanProgress {
  phase: string; found: number; processed: number; added: number; updated: number; skipped: number; failed: number; current?: string | null; done: boolean; error?: string;
}
export interface Status {
  state: "playing" | "paused" | "stopped"; position: number; duration: number | null; track: number; buffering: boolean; speed: number; outRate: number;
}
export interface AudioParams {
  speed: number; semitones: number; preservePitch: boolean; volume: number; muted: boolean; gainDb: number; balance: number;
  normalize: boolean; eqEnabled: boolean; eq: number[]; bassDb: number; trebleDb: number; reverbMix: number; reverbSize: number;
  autopanRate: number; autopanDepth: number; lowpassHz: number; highpassHz: number;
  /** "Original Audio": every speed/pitch/effect stage bypassed (click-free). Not saved between launches. */
  bypass: boolean;
  /** Pre-amp drops by half the largest EQ/shelf boost so boosts don't push into the limiter. */
  autoHeadroom: boolean;
  /** true = 8-band parametric EQ, false = 10-band graphic EQ. */
  eqParametric: boolean;
  peq: PeqBand[];
  // Creative effects (Viral Audio / Audio Packs). Switches are 0/1.
  delayMs: number; delayFeedback: number; delayMix: number; delayPingPong: number;
  satDrive: number; satMix: number; width: number;
  /** 0 off, 1 chorus, 2 flanger, 3 tremolo */
  modKind: number; modRate: number; modDepth: number; modMix: number;
  wow: number; vinylNoise: number; reverseMix: number; reverseMs: number; glitchRate: number; glitchMs: number;
  tapeStopOnPause: number; tapeStopSecs: number;
}
export type PeqKind = "peak" | "lowShelf" | "highShelf" | "lowPass" | "highPass" | "notch";
export interface PeqBand { enabled: boolean; kind: PeqKind; freq: number; gainDb: number; q: number }
export interface TrackFileInfo { codec: string; codecLong: string; sampleRate: number | null; bitsPerSample: number | null; channels: number | null; avgKbps: number | null; lossless: boolean }
/** Memory (MB) and CPU (% of the machine) of the app and its interface processes. */
export interface AppResources { appMb: number; interfaceMb: number; interfaceProcesses: number; cpuPercent: number; interfaceLoaded: boolean }
/** The queue as saved between runs (and handed over during tray-only playback). */
export interface SavedSession { queue: number[]; order: number[]; pos: number; shuffle: boolean; repeat: "off" | "all" | "one"; position: number; radio?: { id: number; title: string } | null }
export type SearchSort = "relevance" | "popular" | "newest";
export type SignalPath = "bitExact" | "resampled" | "stretched";
/** Lyrics from a .lrc file beside the song or its tags. Synced lines carry a start time (s). */
export interface Lyrics { synced: boolean; lines: { t: number | null; text: string }[]; source: "lrc" | "embedded" }
/** Cover colours for the Now Playing backdrop. */
export interface ArtPalette { primary: [number, number, number]; secondary: [number, number, number]; base: [number, number, number]; luma: number }
export interface AudioDiagnostics {
  device: string | null; outRate: number; srcRate: number; underruns: number; missedCallbacks: number; callbacks: number;
  peakLoad: number; avgLoad: number; lufsMomentary: number; lufsProgramme: number; normGainDb: number;
  limiterGrDb: number; truePeakDb: number; bypass: boolean; targetLufs: number; ceilingDbtp: number;
  /** What the signal path is doing right now. */
  path: SignalPath;
  /** Measured loudness of the playing track (static normalisation), when analysed. */
  trackLufs: number | null; loudnessDone: number; loudnessTotal: number;
}
export interface LoadInfo {
  trackId: number; locked: boolean; lockReason: string | null; preview: boolean; licence: string | null;
  provider?: "local" | "soundcloud" | "jamendo"; sourceUrl?: string | null; attribution?: string | null;
}
export interface Licence {
  label: string; url: string | null; playbackAllowed: boolean; commercialUse: boolean | null; derivatives: boolean | null;
  shareAlike: boolean | null; downloadAllowed: boolean | null; territory: string | null;
}
/** A track from any provider (local library, SoundCloud, Jamendo). Missing metadata is null, never guessed. */
export interface UnifiedTrack {
  id: string; providerId: "local" | "soundcloud" | "jamendo" | string; providerName: string; extId: string;
  title: string; artist: string | null; album: string | null; artwork: string | null; duration: number | null; genre: string | null;
  releaseDate: string | null; sourceUrl: string | null; playbackRef: string | null; licence: Licence; attribution: string | null;
  availability: "playable" | "preview" | "blocked" | "unavailable"; audioFormat: string | null; libraryId: number | null; alsoOn: string[];
  raw?: ScTrack;
}
export interface ProviderInfo { id: string; name: string; connected: boolean; needs: string | null; canSearch: boolean; canPlay: boolean; canModifyAudio: string }
export interface ProviderEntity { id: string; extId: string; providerId: string; kind: "artist" | "album"; name: string; artist: string | null; image: string | null; url: string | null; releaseDate: string | null }
export interface SearchResult { tracks: UnifiedTrack[]; artists: ProviderEntity[]; albums: ProviderEntity[]; errors: Record<string, string>; more: string[] }
export interface Ranked<T> { item: T; minutes: number; plays: number }
export interface ListeningSummary {
  start: number; end: number; minutes: number; plays: number; tracks: number; artists: number; daysListened: number; longestStreak: number;
  peakHour: number | null; byHour: number[]; byDay: number[]; topTracks: Ranked<Track>[]; topArtists: Ranked<{ name: string; artwork: string | null; share: number }>[];
  topGenres: Ranked<string>[]; topPacks: Ranked<string>[]; favouriteSpeed: number | null; alteredSpeedShare: number; newDiscoveries: number; recommended: Pick[];
}
export interface RemoteInfo { running: boolean; url: string | null; pairUrl: string | null; pin: string | null; qrSvg: string | null; devices: number; inbox: string | null; error: string | null }
export interface BackupInfo { name: string; created: number; bytes: number; reason: string }
export interface DiscoverSection { id: string; title: string; subtitle: string; provider: string; tracks: UnifiedTrack[]; error: string | null }
export interface VizFrame { bands: number[]; wave: number[]; bass: number; mid: number; treble: number; level: number; beat: boolean }
export type EngineEvent =
  | { type: "trackChanged"; track: number }
  | { type: "ended"; track: number }
  | { type: "error"; track: number | null; message: string }
  | { type: "deviceChanged"; name: string; rate: number };

export type ScAvailability = "playable" | "preview" | "blocked" | "unavailable";
export interface ScTrack {
  urn: string; title: string; user: string | null; userUrl: string | null; userUrn: string | null; permalink: string | null;
  artwork: string | null; genre: string | null; duration: number; createdAt: string | null; plays: number | null; likes: number | null;
  license: string | null; licenseLabel: string; access: string | null; availability: ScAvailability; modifiable: boolean;
}
export interface ScUser { urn: string; username: string; avatar: string | null; permalink: string | null; followers: number | null; tracks: number | null; city: string | null; country: string | null }
export interface ScPlaylist { urn: string; title: string; user: string | null; userUrl: string | null; permalink: string | null; artwork: string | null; trackCount: number | null; duration: number }
export interface ScStatus { hasCredentials: boolean; clientIdHint: string | null; redirectUri: string; signedIn: boolean }
export interface ScAccount { userUrn: string; username: string; avatarUrl: string | null; permalinkUrl: string | null; connectedAt: number }
export interface ShortcutConfig { enabled: boolean; bindings: Record<string, string>; defaults: Record<string, string>; errors?: Record<string, string> }

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const api = {
  tracks: (query: TrackQuery) => invoke<{ total: number; rows: Track[] }>("library_tracks", { query }),
  trackIds: (query: TrackQuery) => invoke<number[]>("library_track_ids", { query }),
  tracksByIds: (ids: number[]) => invoke<Track[]>("library_tracks_by_ids", { ids }),
  track: (id: number) => invoke<Track | null>("library_track", { id }),
  artists: () => invoke<Artist[]>("library_artists"),
  albums: () => invoke<Album[]>("library_albums"),
  genres: () => invoke<Genre[]>("library_genres"),
  stats: () => invoke<Stats>("library_stats"),
  home: () => invoke<HomeData>("library_home"),
  history: (limit = 200, offset = 0) => invoke<HistoryEntry[]>("library_history", { limit, offset }),
  clearHistory: () => invoke<void>("library_clear_history"),
  recordPlay: (trackId: number, seconds: number, speed: number, pack?: string | null) => invoke<void>("library_record_play", { trackId, seconds, speed, pack: pack ?? null }),
  setFavourite: (trackId: number, favourite: boolean) => invoke<void>("library_set_favourite", { trackId, favourite }),
  editTrack: (id: number, edit: Partial<{ title: string; artist: string; album: string; genre: string; year: number; trackNo: number }>, writeToFile: boolean) =>
    invoke<void>("library_edit_track", { id, edit, writeToFile }),
  removeTracks: (ids: number[]) => invoke<void>("library_remove_tracks", { ids }),
  duplicates: () => invoke<DuplicateGroup[]>("library_duplicates"),
  mergeTracks: (keep: number, others: number[]) => invoke<number>("library_merge", { keep, others }),
  hiddenCopies: () => invoke<number>("library_hidden"),
  unhideCopies: () => invoke<number>("library_unhide"),
  recordSkip: (trackId: number) => invoke<void>("library_record_skip", { trackId }),
  fixCandidates: () => invoke<FixCandidate[]>("library_fix_candidates"),
  fixLookup: (id: number) => invoke<FixMatch | null>("library_fix_lookup", { id }),
  fixApply: (fix: { id: number; cover?: string | null } & Partial<{ title: string; artist: string; album: string; genre: string; year: number }>, writeToFile: boolean) => invoke<void>("library_fix_apply", { fix, writeToFile }),
  analysis: () => invoke<[number, number]>("library_analysis"),
  songSoundGet: (trackId: number) => invoke<import("./songSound").SongSound | null>("song_sound_get", { trackId }),
  songSoundSet: (trackId: number, sound: import("./songSound").SongSound | null) => invoke<void>("song_sound_set", { trackId, sound }),
  songSoundsClear: () => invoke<number>("song_sounds_clear"),
  /** A–B loop: repeat [from, to) seconds of the song without a gap, or null to play on. */
  setLoop: (trackId: number, range: [number, number] | null) => invoke<void>("player_set_loop", { trackId, range }),
  clipExport: (trackId: number, start: number, end: number, path: string, format: "mp3" | "flac" | "wav") => invoke<void>("clip_export", { trackId, start, end, path, format }),
  missing: (remove: boolean) => invoke<number>("library_missing", { remove }),
  folders: () => invoke<Folder[]>("library_folders"),
  addFolders: (paths: string[]) => invoke<void>("library_add_folders", { paths }),
  removeFolder: (id: number, removeTracks: boolean) => invoke<void>("library_remove_folder", { id, removeTracks }),
  importFiles: (paths: string[]) => invoke<void>("library_import_files", { paths }),
  rescan: (force = false) => invoke<void>("library_rescan", { force }),
  cancelScan: () => invoke<void>("library_cancel_scan"),

  playlists: () => invoke<Playlist[]>("playlists_list"),
  setPlaylistRules: (id: number | null, name: string | null, rules: import("../components/SmartPlaylist").Rules | null) => invoke<number>("playlist_set_rules", { id, name, rules }),
  smartPreview: (rules: import("../components/SmartPlaylist").Rules) => invoke<Track[]>("smart_preview", { rules }),
  playlistMembership: (trackIds: number[]) => invoke<{ playlistId: number; count: number }[]>("playlist_membership", { trackIds }),
  playlistSetMembership: (id: number, trackIds: number[], on: boolean) => invoke<void>("playlist_set_membership", { id, trackIds, on }),
  createPlaylist: (name: string, trackIds?: number[], description?: string) => invoke<number>("playlist_create", { name, description, trackIds }),
  updatePlaylist: (id: number, p: { name?: string; description?: string; pinned?: boolean }) => invoke<void>("playlist_update", { id, ...p }),
  deletePlaylist: (id: number) => invoke<void>("playlist_delete", { id }),
  playlistTracks: (id: number) => invoke<PlaylistEntry[]>("playlist_tracks", { id }),
  addToPlaylist: (id: number, trackIds: number[]) => invoke<number>("playlist_add", { id, trackIds }),
  removeFromPlaylist: (id: number, entryIds: number[]) => invoke<void>("playlist_remove", { id, entryIds }),
  movePlaylistEntry: (id: number, from: number, to: number) => invoke<void>("playlist_move", { id, from, to }),
  sortPlaylist: (id: number, by: string, desc: boolean) => invoke<void>("playlist_sort", { id, by, desc }),

  settings: () => invoke<Record<string, unknown>>("settings_get_all"),
  setSetting: (key: string, value: unknown) => invoke<void>("settings_set", { key, value }),

  load: (trackId: number, startSecs = 0, autoplay = true) => invoke<LoadInfo>("player_load", { trackId, startSecs, autoplay }),
  play: () => invoke<void>("player_play"),
  pause: () => invoke<void>("player_pause"),
  toggle: () => invoke<boolean>("player_toggle"),
  stop: () => invoke<void>("player_stop"),
  seek: (secs: number) => invoke<void>("player_seek", { secs }),
  /** Queue the next song: gapless, or blended into `current` when that is on. */
  setNext: (trackId: number | null, current: number | null = null) => invoke<boolean>("player_set_next", { trackId, current }),
  mainPart: (trackId: number, secs: number) => invoke<[number, number]>("song_main_part", { trackId, secs }),
  mixCut: (trackId: number, kind: "main" | "random" | "whole", secs: number) => invoke<{ from: number; to: number; bpm: number | null }>("mix_cut", { trackId, kind, secs }),
  mixMake: (title: string, parts: object[], format: string) => invoke<number>("mix_make", { title, parts, format }),
  radio: (seed: number, leaveOut: number[], limit = 15) => invoke<Pick[]>("library_radio", { seed, leaveOut, limit }),
  findInLibrary: (wanted: { title: string; artist: string | null; secs: number }[]) => invoke<(number | null)[]>("library_find", { wanted }),
  status: () => invoke<Status>("player_status"),
  /** Take back the queue that played from the tray while the interface was unloaded. */
  uiAttach: () => invoke<SavedSession | null>("player_ui_attach"),
  uiUnloadReady: () => invoke<void>("ui_unload_ready"),
  resources: () => invoke<AppResources>("app_resources"),
  setParams: (params: Partial<AudioParams>) => invoke<AudioParams>("player_set_params", { params }),
  getParams: () => invoke<AudioParams>("player_get_params"),
  waveform: (trackId: number, points = 600) => invoke<number[]>("player_waveform", { trackId, points }),
  devices: () => invoke<{ devices: string[]; current: string | null }>("audio_devices"),
  setDevice: (name: string | null) => invoke<string>("audio_set_device", { name }),
  listeningSummary: (start: number, end: number, tzOffsetMin: number) => invoke<ListeningSummary>("listening_summary", { start, end, tzOffsetMin }),
  discordConfigure: (enabled: boolean, appId: string | null) => invoke<void>("discord_configure", { enabled, appId }),
  discordPresence: (presence: { title: string; artist: string | null; detail: string | null; playing: boolean; position: number; duration: number | null; url: string | null } | null) =>
    invoke<void>("discord_presence", { presence }),
  remoteSet: (enabled: boolean) => invoke<RemoteInfo>("remote_set", { enabled }),
  remoteInfo: () => invoke<RemoteInfo>("remote_info"),
  remoteForget: () => invoke<RemoteInfo>("remote_forget"),
  libraryBackups: () => invoke<{ folder: string; library: string; backups: BackupInfo[] }>("library_backups"),
  libraryBackupNow: () => invoke<BackupInfo>("library_backup_now"),
  libraryRestore: (name: string) => invoke<void>("library_restore", { name }),
  tapeStop: () => invoke<void>("player_tape_stop"),
  providers: () => invoke<ProviderInfo[]>("providers_list"),
  jamendoSetClientId: (clientId: string | null) => invoke<boolean>("jamendo_set_client_id", { clientId }),
  searchAll: (q: string, opts: { kind?: "tracks" | "artists" | "albums"; providers?: string[]; genre?: string | null; sort?: SearchSort; page?: number } = {}) =>
    invoke<SearchResult>("search_all", { sort: opts.sort ?? "relevance", q, kind: opts.kind ?? "tracks", providers: opts.providers ?? null, genre: opts.genre ?? null, page: opts.page ?? 0 }),
  searchSuggest: (q: string) => invoke<string[]>("search_suggest", { q }),
  discover: () => invoke<{ jamendoReady: boolean; sections: DiscoverSection[] }>("discover_sections"),
  providersRemember: (tracks: UnifiedTrack[]) => invoke<number[]>("providers_remember", { tracks }),
  diagnostics: () => invoke<AudioDiagnostics>("audio_diagnostics"),
  artworkPalette: (path: string) => invoke<ArtPalette | null>("artwork_palette", { path }),
  signalPath: () => invoke<SignalPath>("audio_signal_path"),
  trackLyrics: (trackId: number) => invoke<Lyrics | null>("track_lyrics", { trackId }),
  trackInfo: (trackId: number) => invoke<TrackFileInfo>("audio_track_info", { trackId }),
  eqResponse: (points = 240) => invoke<{ freqs: number[]; db: number[] }>("eq_response", { points }),
  visualiser: (enabled: boolean) => invoke<void>("visualiser_set", { enabled }),

  scStatus: () => invoke<ScStatus>("sc_status"),
  scSetCredentials: (clientId: string | null, clientSecret: string | null) => invoke<ScStatus>("sc_set_credentials", { clientId, clientSecret }),
  scConnect: () => invoke<ScAccount>("sc_connect"),
  scDisconnect: () => invoke<void>("sc_disconnect"),
  scAccount: () => invoke<ScAccount | null>("sc_account"),
  scSearch: <T>(kind: "tracks" | "users" | "playlists", q: string, genre?: string, next?: string) =>
    invoke<{ items: T[]; next: string | null }>("sc_search", { kind, q, genre, next }),
  scPlaylistTracks: (urn: string) => invoke<ScTrack[]>("sc_playlist_tracks", { urn }),
  scUserTracks: (urn: string) => invoke<ScTrack[]>("sc_user_tracks", { urn }),
  scRemember: (tracks: ScTrack[]) => invoke<number[]>("sc_remember", { tracks }),

  gamingSet: (on: boolean) => invoke<void>("gaming_set", { on }),
  gamingGet: () => invoke<boolean>("gaming_get"),
  miniOpen: (onTop = true) => invoke<void>("mini_open", { onTop }),
  miniClose: () => invoke<void>("mini_close"),
  miniOnTop: (onTop: boolean) => invoke<void>("mini_set_on_top", { onTop }),
  showMain: () => invoke<void>("window_show_main"),
  quit: () => invoke<void>("app_quit"),
  info: () => invoke<{ version: string; dataDir: string; cacheDir: string; formats: string[] }>("app_info"),
  trayNowPlaying: (text: string) => invoke<void>("tray_now_playing", { text }),
  shortcuts: () => invoke<ShortcutConfig>("shortcuts_get"),
  applyShortcuts: (enabled: boolean, bindings: Record<string, string>) => invoke<Record<string, string>>("shortcuts_apply", { enabled, bindings }),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}
export { emit };

/** Local artwork paths go through Tauri's asset protocol; remote URLs pass through. */
const THUMB_SIZES = [96, 192, 384, 768];

/** A small cached JPEG of a local cover, sized for `px` CSS pixels on this screen. Remote art
 *  (http/data URLs) is returned as is. Saves decoding full 1000–3000 px covers in lists. */
export function thumbSrc(p: string | null | undefined, px: number): string | null {
  if (!p) return null;
  if (/^https?:/.test(p) || p.startsWith("data:")) return p;
  const want = px * (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1);
  const s = THUMB_SIZES.find((x) => x >= want) ?? THUMB_SIZES[THUMB_SIZES.length - 1];
  try {
    return `${convertFileSrc(p, "thumb")}?s=${s}`;
  } catch {
    return null;
  }
}

export function artSrc(p: string | null | undefined): string | null {
  if (!p) return null;
  if (/^https?:/.test(p) || p.startsWith("data:")) return p;
  try {
    return convertFileSrc(p);
  } catch {
    return null;
  }
}
