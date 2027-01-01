# Lottie vector references

The JSON files are original fixtures for these tests. The PNGs are Chromium
screenshots rendered by lottie-web 5.13.0 with its SVG renderer. No player
code is needed to run the tests.

To recapture a frame, load the JSON as `animationData` in
`lottie.loadAnimation` with `autoplay: false`, then call
`goToAndStop(frame, true)` on `DOMLoaded`. Use a marginless page with
background `#0a0a14` and an animation container of 96 by 64 or 120 by 80
CSS pixels, at device pixel ratio 1. Capture the page at the container size.
The PNG names give the animation, absolute frame, and width.
