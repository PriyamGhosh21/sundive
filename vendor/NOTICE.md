# Code from other projects

## Freefall

`freefall/` holds six Rust crates copied from https://github.com/walidboulanouar/freefall
(commit c89fa5c716976a803c3475888eeb80e86e37f5a8), `clients/`: protocol, core, windows,
brain/pycompat, brain/gate and brain/lines. MIT License, Copyright (c) 2026 Freefall
contributors; the full text is in `freefall/LICENSE`. The sources are unchanged. Only the
workspace member list was narrowed, and tests outside `src/` were left out.

## Opensky

The instructions given to the model in `src/pilot.rs` are adapted from
https://github.com/saadkamal/opensky (commit 1740d9ebdb0a1999cabd8ae53bee2277654dc150),
`app/realtime.js`. MIT License, Copyright (c) 2026 Saad Kamal and Opensky contributors:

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

Changed from the copied Freefall source: `WinCapture` has a `max_edge` field, so a slow local model can be sent
smaller screenshots.

## Piper and its voices

Spoken replies can use [Piper](https://github.com/rhasspy/piper) (MIT, release 2023.11.14-2) with voices from
[rhasspy/piper-voices](https://huggingface.co/rhasspy/piper-voices), tag v1.0.0. They are not part of this
source: they sit in `%APPDATA%\Sundive\speech` and are run as a separate program. Each voice has its own
licence, named in its model card. Piper bundles espeak-ng (GPL-3.0).

## whisper.cpp

Voice input runs the whisper.cpp program (build b5907, MIT, https://github.com/ggml-org/whisper.cpp) with the
`ggml-base.en.bin` model (OpenAI Whisper, MIT). Neither is part of this source tree.
