/** English UI dictionary. Same shape as ar.js; add a language by copying this file. */
export const EN = {
  shell: {
    brand: "MediaHub", navSearch: "Search", navQueue: "Download Queue",
    navLibrary: "Library", navSettings: "Settings",
    weakPcOn: "Light performance mode on", weakPcOff: "Standard performance mode",
    downloading: (a,t)=>`Downloading ${a} of ${t} items`,
    paused: (c,t)=>`Paused (${c}/${t} completed)`,
    completed: (c,t)=>`Completed ${c} of ${t} items`,
    adTag: "Ad", adTitle: "Optional ad space",
    adBody: "This space supports development of the free MediaHub player. Close it anytime with the button above, and show it again later from Settings.",
    adHide: "Hide this space", adClose: "Close ad",
  },
  formats: { video1080p:"Video 1080p (MP4)", video720p:"Video 720p (MP4)", video480p:"Video 480p (MP4)", audio_opus:"High-quality audio (Opus)", audio_mp3:"Compatible audio (MP3)" },
  statuses: { queued:"Queued", downloading:"Downloading", paused:"Paused", completed:"Completed", failed:"Failed", canceled:"Canceled" },
  errors: { empty_query:"Enter a search term first.", job_not_found:"Download job not found.", invalid_state_transition:"This action is not available in the job's current state.", library_item_not_found:"Item not found in library.", invalid_settings:"Invalid settings value.", engine_failure:"Download engine error.", io_failure:"Could not read or write to disk.", serialization_failure:"Could not save data locally." },
  search: { title:"Search media", subtitle:"Search the index and add items straight to the managed download queue.", placeholder:"Search by title or channel (e.g. Rust, Tauri, GPUI)...", submit:"Search", addToQueue:"Add to queue", emptyHint:"Type a term to start, or try Rust or Tauri.", addedToast:"Added to the download queue." },
  queue: { title:"Download Queue", subtitle:"Overall and per-file progress with instant control.", clearFinished:"Clear finished", pause:"Pause", resume:"Resume", cancel:"Cancel", empty:"The queue is empty. Add files from Search." },
  library: { title:"Local Library", subtitle:"Completed items indexed on your device.", filterPlaceholder:"Filter library by title or channel...", remove:"Remove from index", empty:"No files yet. Completed downloads will appear here automatically." },
  settings: { title:"Settings", subtitle:"Tune performance for weak PCs, concurrency, and save path.", downloadDir:"Download folder", downloadDirDesc:"Default path for completed video and audio files.", weakPcMode:"Weak-PC mode (Ryzen 3 3400G / Vega 11)", weakPcModeDesc:"Caps concurrency at 2 and uses 512 KiB chunks to reduce CPU and memory pressure.", maxConcurrency:"Max concurrent downloads", maxConcurrencyDesc:"Active downloads at once (locked to 2 in weak-PC mode).", avoidAv1:"Avoid AV1", avoidAv1Desc:"Prefer H.264 / VP9 to avoid software AV1 decode on Vega 11.", defaultFormat:"Default format", defaultFormatDesc:"Format preselected on the Search screen.", showAd:"Show side ad space", showAdDesc:"Show or hide the side ad space anytime.", language:"Interface language", languageDesc:"Choose interface language and direction.", engineUpdate:"Engine update (mh)", engineUpdateDesc:"Update only the download engine without reinstalling the launcher.", engineCheck:"Check for update", engineApply:"Update engine", engineRollback:"Roll back", engineChecking:"Checking...", engineApplying:"Downloading and verifying engine...", engineRollingBack:"Rolling back...", engineInstalled:(v)=>v?`Installed: ${v}`:"Engine not installed by launcher yet", engineAvailable:(v)=>`Update available: ${v}`, engineUpToDate:"Engine is up to date", engineApplied:"Engine updated", engineRolledBack:"Rolled back to previous engine", save:"Save settings", savedToast:"Settings saved." },
};
