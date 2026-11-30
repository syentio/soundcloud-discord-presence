// Forwards player state to SoundCloudRPC.exe through Chrome native messaging.
// Chrome starts the exe on connect and closes it when the port closes.
// With several SoundCloud tabs, only the one that last played is forwarded.
// shortcut: state lives in memory and is lost if the worker sleeps; the 1 s
// messages keep it awake while a SoundCloud tab is open, which is when it matters.
const HOST = 'com.soundcloud_rpc.host';
const RETRY_MS = 10000; // host not installed: don't retry every second

let port = null;
let lastFail = 0;
let activeTab = null;

// What the popup shows.
const status = {
  track: null, // last state from the active SoundCloud tab
  host: 'idle', // idle | connected | error
  hostError: null,
  discord: 'idle', // idle | connected | error (reported by the host)
  discordError: null,
};

function getPort() {
  if (port) return port;
  if (Date.now() - lastFail < RETRY_MS) return null;
  port = chrome.runtime.connectNative(HOST);
  status.host = 'connected';
  status.hostError = null;
  port.onMessage.addListener((msg) => {
    if (msg.updated) return chrome.runtime.reload(); // helper installed a new version: load its files
    status.discord = msg.discord;
    status.discordError = msg.error || null;
  });
  port.onDisconnect.addListener(() => {
    const err = chrome.runtime.lastError?.message || 'Helper stopped';
    console.warn('SoundCloudRPC host disconnected:', err);
    Object.assign(status, { host: 'error', hostError: err, discord: 'idle', discordError: null });
    port = null;
    lastFail = Date.now();
  });
  return port;
}

// After an install or update, open SoundCloud tabs still run the old content script, which
// stops itself. Start the new one there so presence keeps going without a tab reload.
chrome.runtime.onInstalled.addListener(async () => {
  for (const tab of await chrome.tabs.query({ url: 'https://soundcloud.com/*' })) {
    chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ['content.js'] }).catch(() => {});
  }
});

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (!sender.tab) {
    sendResponse(status); // popup asking
    return;
  }
  if (msg.playing) activeTab = sender.tab.id;
  else if (sender.tab.id !== activeTab) return;
  status.track = { ...msg, seen: Date.now() };
  getPort()?.postMessage(msg);
});
