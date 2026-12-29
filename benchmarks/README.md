# PlausibleOS benchmarks

![Native ARM64 and Windows 3.1 timing comparison](results/m4-max.svg)

| Batch | Native Rust | Windows 3.1 in DOSBox-X | Ratio |
|---|---:|---:|---:|
| 128 offscreen scrolls | 0.637 ms | 179.547 ms | 282× |
| 256 Notepad characters | 3.219 ms | 43.492 ms | 13.5× |
| 100 Paintbrush redraws | 23.740 ms | 115.199 ms | 4.9× |

The table uses the fastest Windows median for each batch. The normal core won on scrolling. The dynamic core won on Notepad and Paintbrush. All three used the 400,000 cycle setting.

[Raw measurements](results/m4-max.json) include every warmup, empty control, timed batch, binary hash and test input hash. To check the numbers and open the interactive report, use Python 3.9 or later in the repository root.

```sh
python3 benchmarks/report.py benchmarks/results/m4-max.json
```

Open `dist/Benchmark.html` locally. It includes every measured point and a selector for the DOSBox-X settings. The command also writes the CSV, JSON and SVG files. Run `python3 benchmarks/test_report.py` to check the exports and test invalid inputs. Reading the results needs no copy of Windows.

## What ran

The same Mac ran native ARM64 Rust and the 3.10.0.103 source build of Windows 3.1 in DOSBox-X. The runner compares the guest applications, USER, GDI, KERNEL, VGA driver and WIN386 against the local NODEBUG outputs before measuring. The original retail disks and physical 486 hardware were outside this comparison.

| Batch | Timed operations | Checks outside the timer |
|---|---|---|
| GDI | Scroll a 320 × 200 viewport across a 352 × 224 bitmap 128 times. Each step does a clipped BitBlt, draws a 13 × 11 marker with PatBlt and reads one pixel. | An [independent renderer](viewport.py) checks 128 samples and all 64,000 logical pixels of the last frame. |
| Notepad | Enter the 16 bytes `PlausibleOS 123 ` sixteen times, one character at a time. Request a repaint after each. | Read all 256 bytes back and check their order. Verify a 569 × 320 edit area. |
| Paintbrush | Repaint the same 320 × 200 bitmap 100 times. | Erase one screen pixel before timing and require its restoration. Check 11 guest colors and all 64,000 native pixels. |
| Empty | Write the timing markers without application work. | Check marker contents and host timestamps. Keep this overhead in the Windows measurements. |

The [Win16 app driver](win16/POSBENCH.C) sends WM_CHAR to Notepad and calls UpdateWindow. Windows can repaint only the affected region. [Rust](../examples/benchmark.rs) redraws the clipped edit area. Paintbrush invalidates its entire image child on Windows. The Rust editor clips to the paper while still visiting its other controls. [GDI](win16/GDIBENCH.C) uses two offscreen Windows device contexts. Rust uses its [production bitmap routines](../src/gdi/raster.rs) and keeps each intermediate frame observable. Both implementations convert the source bitmap to their own pixel format before timing.

Calculator correctly returned 579 for 123 + 456. This build substitutes a local WIN87EM.DLL because the source archive lacks the original runtime. Unhandled floating point interrupts made Calculator unsuitable for timing.

## How to read the ratios

Each sample starts a new process. Each Windows sample boots a fresh disposable copy in 386 enhanced mode with 32 MB of memory and VGA. The clock starts after setup and the initial draw. Input devices, file loading, startup, validation, Metal presentation and physical display refresh fall outside the timed workload.

The guest writes two markers on the mounted host filesystem. The runner measures elapsed time between their APFS change timestamps and checks it against monotonic polling. DOS rounds modification and birth times. The guest tick counter is diagnostic only. Rust uses a monotonic timer around the calls.

The runner shuffles each round with a fixed seed. It discards round zero from the statistics and retains every subsequent sample. The chart divides the lowest Windows median for each task by the corresponding native median. The five requested DOSBox-X settings pair normal or dynamic cores with max or 400,000 cycles, plus normal at 60,000. These are emulator settings. The ratios describe these workloads on this Mac.

## Run the experiment

For new timings, use an Apple Silicon Mac, Rust, DOSBox-X, Python and your own Windows 3.1 build. The runner expects the following local layout under `--build`.

```text
boot.clean/WINDOWS/           bootable VGA installation
d/WIN31/BUILD/NODEBUG/       matching binaries, NOMOUSE.DRV, WIN87EM.DLL
d/WIN31/CORE/INC/            Windows headers
d/WIN31/CORE/LIBW/LIBW.LIB
d/WIN31/DEV/TOOLS/           Microsoft C 6.00A, LINK 5.20 and WINSTUB.EXE
d/WIN31/DEV/INC/
d/WIN31/DEV/LIB/SLIBCAW.LIB
```

```sh
# Optional. Build the earlier Rust version with the identical benchmark driver.
benchmarks/control.sh
python3 benchmarks/run.py --build "$HOME/work/win31-build" --rounds 15 \
  --control target/posbench/previous --output target/posbench/local.json
python3 benchmarks/report.py target/posbench/local.json
```

Omit the first command and the `--control` argument to measure just the current code against Windows. Choose a new output name for each run. The driver stops on a missing marker, clock disagreement or failed output check. A partial log is diagnostic data and cannot generate a completed report.
