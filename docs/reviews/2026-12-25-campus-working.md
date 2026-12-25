# Reading a working agent from across campus

The old marker was a 0.21 × 0.11 × 0.21 block. At the initial camera distance even moving arms changed
only a few pixels. The same block now becomes a 1.12 × 0.24 × 0.44 bar while the agent works. Its dimensions
come from one shared transform. No extra mesh, draw call or animation is needed. The closer view on a floor
keeps its light, and requests for attention keep their separate exclamation and halo.

## Static comparison

On blackview, Chromium at 1440 × 900 showed one working and one idle fake agent per building, with no pending
requests. The baseline was `9b60f21d4ff0`. Both versions used the initial camera and reduced motion. In three
buildings, only three regions differed by more than 22 in any RGB channel. Each region covered 48–55 changed
pixels in dark mode and 54–65 in light mode. Five buildings exercise the shared crowd batch. The difference
across the campus there was 174 pixels in dark mode and 200 in light mode. These counts compare versions.
Two captures of each version 750 ms apart were identical in both themes at both sizes.

## Frame times

Ten runs of each version in turn, five buildings with one working agent each, dark theme, motion on, 10 s a run after 4 s of settling.
Headless Chromium draws in software here, so a frame takes about 0.2 s. The first five pairs hinted at slower frames (208 to 215 ms on
average), so five more were run.

| 20 runs | before | after |
|---|---|---|
| Work in a frame callback, p50 / p95 | 0.8 / 1.3 ms | 0.8 / 1.4 ms |
| Time between frames, p50 / p95 | 200.1 / 249.9 ms | 216.6 / 250.0 ms |
| Time between frames, mean of the run means | 211 ms (206 to 228) | 213 ms (207 to 224) |

The frame times come in steps of 16.7 ms, so the middle value is one step apart. The run means differ by 1.9 ms, no more than chance
gives (permutation test over all 20 runs, p = 0.50). A difference of a few percent could stay hidden in this spread. No real graphics
card was measured.
