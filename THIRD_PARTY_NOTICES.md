# Third-party notices

## G7 InputBridge and G7 Bridge (MIT)

The Windows GIP channel (`crates/win-device`: factory registration, the `IGipAggregation` contract and
object lifetimes), the session timing and the default IMU calibration are based on
[G7 InputBridge](https://github.com/Rayekkk/G7InputBridge), a fork of
[G7 Bridge](https://github.com/link007113/G7Bridge). They were rewritten in Rust.

```text
MIT License

This license applies to G7 InputBridge's own code. Bundled third-party components
retain their separate terms; see NOTICE.md and DEPENDENCIES.md.

Copyright (c) 2026 Rayek (G7 InputBridge)
Copyright (c) 2026 link007113 (G7 Bridge, on which G7 InputBridge is based)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## HIDMaestro (MIT)

The HID descriptors and feature report answers in `crates/virtual-pad` come from the `steam-controller-2` and
`dualsense` profiles of [HIDMaestro](https://github.com/hifihedgehog/HIDMaestro).

```text
MIT License

"And we talk of Christ, we rejoice in Christ, we preach of Christ, we prophesy of Christ,
and we write according to our prophecies, that our children may know to what source they
may look for a remission of their sins." — 2 Nephi 25:26

Glory, honor, and praise to the Lord Jesus Christ, the source of all truth and salvation, forever and ever.

Copyright (c) 2026 HIDMaestro Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Sources of facts only

No code was copied from these projects. Their documentation and sources were read for protocol facts,
packet layouts and axis conventions.

- [g7ctl](https://github.com/questionablesyntax/g7ctl) (GPL-3.0; its `pyg7` library is Apache-2.0)
- [g7motion](https://github.com/VIGO-VI/g7motion) (GPL-3.0)
- [gamesir-linux-tools](https://github.com/broroeror/gamesir-linux-tools) (MIT)
- [sc2dsu](https://github.com/KillerPixelCrew/sc2dsu) (MIT)
- [SDL](https://github.com/libsdl-org/SDL) (Zlib)
- [libvirtualgamepad](https://github.com/Nonary/libvirtualgamepad) (MIT, Copyright (c) 2026 Chase Payne): the request
  layout of its driver. The driver itself is downloaded by `scripts/virtual-pad-driver.ps1`, not shipped here.
- [usbip-win2](https://github.com/vadimgrn/usbip-win2) (BSD-2-Clause) and the Linux USB/IP protocol document
- [Dolphin](https://github.com/dolphin-emu/dolphin) (GPL-2.0-or-later)

Because g7ctl and g7motion are GPL, do not port code from them into this project.

## Window

`g7gyro-ui` uses [egui and eframe](https://github.com/emilk/egui) (MIT OR Apache-2.0). They embed the Ubuntu Light and
Hack fonts and two emoji fonts, under the Ubuntu Font Licence 1.0, the SIL Open Font License 1.1 and the MIT license.
