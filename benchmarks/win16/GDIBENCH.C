/* Win16 GDI viewport workload. Build with the locally installed SDK. */
#include <windows.h>

#define SWIDTH 352
#define SHEIGHT 224
#define WIDTH 320
#define HEIGHT 200
#define MAX_STEPS 1024
#define SOURCE_BYTES 39424U
#define OUTPUT_BYTES 32000U

typedef struct { WORD x, y, left, top, px, py; } STEP;
typedef struct { BITMAPINFOHEADER head; RGBQUAD colors[16]; } INFO;
static STEP steps[MAX_STEPS];
static COLORREF probes[MAX_STEPS];
static INFO info;
static char report[512];
static char *phase;
static HDC device, src, dst;
static HBITMAP a, b, oldA, oldB;
static HBRUSH yellow, oldBrush;
static HGLOBAL mem;
static BYTE FAR *buffer;
static int frames, done;
static DWORD elapsed;

static int save(LPCSTR name, LPCSTR hdr, UINT n, LPCSTR data, UINT size)
{
    HFILE f = _lcreat(name, 0);
    int ok;
    if (f == HFILE_ERROR) return 0;
    ok = (!n || _lwrite(f, hdr, n) == n) && _lwrite(f, data, size) == size;
    return _lclose(f) != HFILE_ERROR && ok;
}

static int load(void)
{
    HFILE f;
    LONG size;
    int ok;
    phase = "steps";
    f = _lopen("C:\\STEPS.BIN", OF_READ);
    if (f == HFILE_ERROR) return 0;
    size = _llseek(f, 0L, 2);
    if (size < 12L || size > (LONG)sizeof(steps) || size % 12L) {
        _lclose(f);
        return 0;
    }
    _llseek(f, 0L, 0);
    ok = _lread(f, steps, (UINT)size) == (UINT)size;
    _lclose(f);
    if (!ok) return 0;
    frames = (int)(size / 12L);
    phase = "scene";
    mem = GlobalAlloc(GMEM_MOVEABLE, (DWORD)SOURCE_BYTES);
    if (!mem || !(buffer = (BYTE FAR *)GlobalLock(mem))) return 0;
    f = _lopen("C:\\SCENE.DIB", OF_READ);
    if (f == HFILE_ERROR) return 0;
    ok = _lread(f, &info, sizeof(info)) == sizeof(info) &&
        _lread(f, buffer, SOURCE_BYTES) == SOURCE_BYTES;
    _lclose(f);
    return ok && info.head.biSize == 40L && info.head.biWidth == SWIDTH &&
        info.head.biHeight == SHEIGHT && info.head.biBitCount == 4 &&
        info.head.biPlanes == 1 && info.head.biCompression == BI_RGB;
}

static int prepare(void)
{
    phase = "device";
    device = GetDC(NULL);
    if (!device || GetDeviceCaps(device, HORZRES) != 640 ||
        GetDeviceCaps(device, VERTRES) != 480 ||
        GetDeviceCaps(device, PLANES)*GetDeviceCaps(device, BITSPIXEL) != 4) return 0;
    phase = "bitmaps";
    src = CreateCompatibleDC(device);
    dst = CreateCompatibleDC(device);
    a = CreateDIBitmap(device, &info.head, CBM_INIT, buffer, (LPBITMAPINFO)&info, DIB_RGB_COLORS);
    b = CreateCompatibleBitmap(device, WIDTH, HEIGHT);
    yellow = CreateSolidBrush(RGB(255, 255, 0));
    if (!src || !dst || !a || !b || !yellow) return 0;
    oldA = SelectObject(src, a);
    oldB = SelectObject(dst, b);
    oldBrush = SelectObject(dst, yellow);
    if (!oldA || !oldB || !oldBrush) return 0;
    return PatBlt(dst, 0, 0, WIDTH, HEIGHT, BLACKNESS);
}

static int run(void)
{
    DWORD t0, t1;
    int i;
    STEP *s;
    phase = "start";
    if (!save("C:\\START.MRK", NULL, 0, "1", 1)) return 0;
    t0 = GetTickCount();
    for (i = 0; i < frames; ++i) {
        s = &steps[i];
        if (!BitBlt(dst, -(int)s->x, -(int)s->y, SWIDTH, SHEIGHT, src, 0, 0, SRCCOPY)) break;
        if (!PatBlt(dst, s->left, s->top, 13, 11, PATCOPY)) break;
        probes[i] = GetPixel(dst, s->px, s->py);
    }
    t1 = GetTickCount();
    if (!save("C:\\END.MRK", NULL, 0, "1", 1)) return 0;
    elapsed = t1 - t0;
    done = i;
    phase = "draw";
    return done == frames;
}

static int dump(void)
{
    phase = "readback";
    SelectObject(dst, oldB);
    oldB = NULL;
    info.head.biWidth = WIDTH;
    info.head.biHeight = HEIGHT;
    info.head.biSizeImage = OUTPUT_BYTES;
    if (GetDIBits(device, b, 0, HEIGHT, buffer, (LPBITMAPINFO)&info, DIB_RGB_COLORS) != HEIGHT)
        return 0;
    phase = "save";
    return save("C:\\FRAME.DIB", (LPCSTR)&info, sizeof(info), (LPCSTR)buffer, OUTPUT_BYTES) &&
           save("C:\\PROBES.BIN", NULL, 0, (LPCSTR)probes, frames*sizeof(COLORREF));
}

int PASCAL WinMain(HINSTANCE current, HINSTANCE prev, LPSTR cmd, int show)
{
    int ok;
    (void)current; (void)prev; (void)cmd; (void)show;
    ok = load() && prepare() && run() && dump();
    if (oldA) SelectObject(src, oldA);
    if (oldB) SelectObject(dst, oldB);
    if (oldBrush) SelectObject(dst, oldBrush);
    if (src) DeleteDC(src);
    if (dst) DeleteDC(dst);
    if (a) DeleteObject(a);
    if (b) DeleteObject(b);
    if (yellow) DeleteObject(yellow);
    if (device) ReleaseDC(NULL, device);
    if (buffer) GlobalUnlock(mem);
    if (mem) GlobalFree(mem);
    if (ok) phase = "done";
    wsprintf(report, "MODE=GDI\r\nPHASE=%s\r\nGUEST_MS=%lu\r\nITERATIONS=%d\r\n"
         "ACTIONS=%d\r\nPROBES=%d\r\nOBSERVED=320x200\r\nPASS=%d\r\n",
         (LPSTR)phase, elapsed, frames, 3*done, done, ok);
    save("C:\\RESULT.TXT", NULL, 0, report, lstrlen(report));
    return !ok;
}
