// test.html only, before the page's first script: no check may open a real microphone or a real MIDI device.
//
// Both ways a page asks for one say no here. A page's own test.js puts its made-up ones over these, and marks them `ours`
// as these are. Whoever drives a test page looks for window.__standIn before pressing anything. window.__asked counts how
// often these two were asked: a page that asks for a device as it loads, before its checks begin, is found by that.
(() => {
  window.__asked = 0;
  const refuse = async () => {
    window.__asked += 1;
    throw new DOMException('This is a test page: it opens no device.', 'NotAllowedError');
  };
  const getUserMedia = () => refuse();
  const requestMIDIAccess = () => refuse();
  getUserMedia.ours = true;
  requestMIDIAccess.ours = true;
  // The whole object: WebKit lets go of a function that is set on its own one.
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    value: { getUserMedia, enumerateDevices: async () => [], addEventListener() {}, removeEventListener() {} },
  });
  Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: requestMIDIAccess });
  window.__standIn = true;
})();
