// What a device's web view runs first in every frame of a live page shown over the phone link
// (`remote::live`). This computer's web views switch WebRTC off, since its peer connections reach
// the network through ICE, which the block list does not cover. A phone's web view has no such
// switch, so the page loses the constructors instead. A frame the page makes and reaches into
// before this runs in it keeps them.
(function () {
  ["RTCPeerConnection", "webkitRTCPeerConnection"].forEach(function (name) {
    try {
      Object.defineProperty(window, name, {
        value: undefined,
        configurable: false,
        writable: false,
      });
    } catch (error) {
      console.error("WebRTC could not be taken from the page", error);
    }
  });
})();
