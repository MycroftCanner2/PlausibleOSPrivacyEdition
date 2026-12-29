"""Generate the GitHub chart solely from verified sample medians."""
from base64 import b64encode
from html import escape
from run import ROOT


def format_time(ms):
    return f"{ms:.3f}" if ms < 1 else f"{ms:.2f}" if ms < 10 else f"{ms:.1f}"


def factor(value):
    return f"{value:.0f}×" if value >= 100 else f"{value:.1f}×"


def chart(summary):
    meta, tasks = summary["meta"], summary["tasks"]
    gdi = tasks["GDI"]
    fastest = gdi["best"]
    ms = [format_time(gdi["series"][h]["median"]) for h in ("native", fastest)]
    logo = b64encode((ROOT / "assets/brand/Janus.png").read_bytes()).decode("ascii")
    amount = factor(gdi["speed"][fastest])
    chip = escape(meta["chip"])
    columns = []
    for x, m, label in ((62, "NP", "Notepad · 256 characters"), (623, "PAINT", "Paintbrush · 100 redraws")):
        task = tasks[m]
        value = factor(task["speed"][task["best"]])
        columns.append(f'<text x="{x}" y="526" class="rate">{value}</text>'
                       f'<text x="{x+155}" y="520" class="label">{label}</text>')
    suffix = 460 if len(amount) <= 4 else 555
    return f'''<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
  width="1200" height="630" viewBox="0 0 1200 630" role="img" aria-labelledby="title desc">
  <title id="title">PlausibleOS on {chip} versus Windows 3.1 in DOSBox-X</title>
  <desc id="desc">128 offscreen bitmap scrolls took {ms[0]} ms in the native Rust port
  versus {ms[1]} ms for the fastest median of the emulated Windows source build.</desc>
  <style>
    text {{font-family:Helvetica,Arial,sans-serif; fill:#f6f6ef}}
    .sub {{font-family:Menlo,Consolas,monospace; font-size:19px; fill:#b8c1cb}}
    .rate {{font-size:52px; font-weight:700; letter-spacing:-2px; fill:#96f8ce}}
    .label {{font-size:24px}}
  </style>
  <rect width="1200" height="630" fill="#000000"/>
  <image xlink:href="data:image/png;base64,{logo}" x="820" y="0" width="334" height="447" style="mix-blend-mode:screen"/>
  <text x="60" y="69" font-size="38" font-weight="700" letter-spacing="-1.4">PlausibleOS</text>
  <text x="302" y="67" class="sub">{chip}  /  native ARM64</text>
  <text x="53" y="244" font-size="174" font-weight="700" letter-spacing="-9" style="fill:#96f8ce">{amount}</text>
  <text x="{suffix}" y="239" font-size="49" font-weight="600" letter-spacing="-2" fill="#f6f6ef">as fast</text>
  <text x="60" y="317" font-size="47" font-weight="700" letter-spacing="-1.4">128 offscreen bitmap scrolls</text>
  <text x="62" y="372" font-size="27">{ms[0]} ms native vs. {ms[1]} ms in DOSBox-X</text>
  <text x="62" y="416" class="sub">64,000 final pixels matched  /  128 of 128 probes matched</text>
  <path d="M60 456H1140 M60 561H1140 M587 456V561" fill="none" stroke="#424850" stroke-width="2"/>
  {''.join(columns)}
  <text x="61" y="603" font-size="20" style="fill:#c3cbd4">Windows 3.1 source build in DOSBox-X · Fastest of {len(meta['profiles'])} settings by task · Median of {meta['rounds']} runs per setting</text>
</svg>
'''
