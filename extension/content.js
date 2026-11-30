// Reads the SoundCloud player bar once a second and hands it to background.js.
// Uses title/aria attributes, not visible text, because labels are localised.
// Wrapped in a function because background.js may inject it again after an update.
(() => {
  const q = (s) => document.querySelector(s);

  function readPlayer() {
    const link = q('.playbackSoundBadge__titleLink');
    if (!link) return null;
    const bar = q('.playbackTimeline__progressWrapper');
    const bg = q('.playbackSoundBadge__avatar .image span')?.style.backgroundImage || '';
    const art = bg.match(/url\("?(https:\/\/[^"?)]+)/)?.[1];
    const artist = q('.playbackSoundBadge__lightLink');
    return {
      title: link.title,
      artist: artist?.title || '',
      url: link.href.split('?')[0],
      artistUrl: artist?.href ? artist.href.split('?')[0] : null,
      artwork: art ? art.replace('-t50x50.', '-t500x500.') : null,
      pos: Number(bar?.getAttribute('aria-valuenow')) || 0,
      dur: Number(bar?.getAttribute('aria-valuemax')) || 0,
      playing: !!q('.playControls__play.playing'),
    };
  }

  const timer = setInterval(() => {
    // Extension reloaded or updated while this tab was open ("Extension context invalidated"):
    // this old copy can't talk to it anymore, so stop. background.js starts the new copy.
    if (!chrome.runtime?.id) return clearInterval(timer);
    const state = readPlayer();
    if (state) chrome.runtime.sendMessage(state).catch(() => {});
  }, 1000);
})();
