/* Original Win16-only workload driver. Built with Microsoft C 6.00A.
   No application source, hooks, patches, or synthetic input at host level. */
#include <windows.h>

#define NP_EDIT 15
#define CALC_DISPLAY 414
#define PB_IMAGE 1
#define NP_COUNT 256
#define CALC_COUNT 32
#define PB_COUNT 100
#define WAIT_MS 12000UL

static char result[1024], text[512], note[128], observed[128];
static char phrase[] = "PlausibleOS 123 ";
static WORD keys[] = {81, '1', '2', '3', 92, '4', '5', '6', 111};
static char startName[20], stopName[20], resultName[20];
static HWND parent, child;
static DWORD elapsed;
static int actions, iterations, pass, probes;
static char *phase;

static int putFile(LPCSTR file, LPCSTR contents)
{
    HFILE h = _lcreat(file, 0);
    UINT n, len;
    if (h == HFILE_ERROR) return 0;
    len = lstrlen(contents);
    n = _lwrite(h, contents, len);
    return (_lclose(h) != HFILE_ERROR && n == len);
}

static void trace(LPCSTR message)
{
    HFILE h = _lopen("C:\\DEBUG.TXT", OF_WRITE);
    if (h == HFILE_ERROR) h = _lcreat("C:\\DEBUG.TXT", 0);
    if (h == HFILE_ERROR) return;
    _llseek(h, 0L, 2);
    _lwrite(h, message, lstrlen(message));
    _lwrite(h, "\r\n", 2);
    _lclose(h);
}

static int launch(LPCSTR command, LPCSTR cls, int id)
{
    DWORD now;
    UINT status;
    phase = "launch";
    trace(command);
    status = WinExec(command, SW_SHOWNORMAL);
    wsprintf(note, "WinExec=%u", status);
    trace(note);
    if (status <= 32) return 0;
    phase = "window";
    now = GetTickCount();
    do {
        Yield();
        parent = FindWindow(cls, NULL);
        if (!parent || !IsWindowVisible(parent)) continue;
        child = GetDlgItem(parent, id);
        if (child && IsWindowVisible(child)) {
            UpdateWindow(parent);
            UpdateWindow(child);
            GetClassName(child, text, sizeof(text));
            wsprintf(note, "parent=%u child=%u class=%s", (UINT)parent, (UINT)child, (LPSTR)text);
            trace(note);
            return 1;
        }
    } while (GetTickCount() - now < WAIT_MS);
    return 0;
}

static int validateCalc(void)
{
    char *p = text;
    if (!GetWindowText(child, text, sizeof(observed))) return 0;
    lstrcpy(observed, text);
    while (*p == ' ') ++p;
    return lstrcmp(p, "579.") == 0 || lstrcmp(p, "579") == 0;
}

static int validateNote(void)
{
    int i, n, copied;
    text[0] = 0;
    n = (int)SendMessage(child, WM_GETTEXTLENGTH, 0, 0L);
    copied = (int)SendMessage(child, WM_GETTEXT, sizeof(text), (LPARAM)(LPSTR)text);
    wsprintf(observed, "length=%d copied=%d buffer=%d", n, copied, lstrlen(text));
    if (n != NP_COUNT || copied != NP_COUNT || lstrlen(text) != NP_COUNT) return 0;
    for (i = 0; i < n; ++i)
        if (text[i] != phrase[i % 16]) return 0;
    return 1;
}

static int validatePaint(void)
{
    static int points[][2] = {{10,10},{190,10},{210,10},{230,10},
                             {250,10},{270,10},{290,10},{310,10},
                             {130,30},{10,90},{10,190}};
    static DWORD rgb[] = {0x000000L,0x0000ffL,0x00ff00L,0x00ffffL,
                           0xff0000L,0xff00ffL,0xffff00L,0xffffffL,
                           0x0000ffL,0xff0000L,0x00ffffL};
    int i;
    DWORD px;
    HDC dc = GetDC(child);
    RECT r;
    GetClientRect(child, &r);
    wsprintf(observed, "client=%dx%d", r.right, r.bottom);
    if (!dc) return 0;
    probes = 0;
    for (i = 0; i < 11; ++i) {
        px = GetPixel(dc, points[i][0], points[i][1]);
        if (px == rgb[i]) ++probes;
        else {
            wsprintf(note,"pixel x=%d y=%d got=%lx expected=%lx", points[i][0],
                     points[i][1], px, rgb[i]);
            trace(note);
        }
    }
    ReleaseDC(child, dc);
    return probes == 11 && r.right == 320 && r.bottom == 200;
}

/* A temporary screen pixel is deliberately erased before the timed region.
   This changes only the DC, not the bitmap. The first paint must restore it. */
static int primePaint(void)
{
    COLORREF original, changed;
    HDC dc;
    dc = GetDC(child);
    if (!dc) return 0;
    original = GetPixel(dc, 10, 10);
    SetPixel(dc, 10, 10, RGB(255, 255, 255));
    changed = GetPixel(dc, 10, 10);
    ReleaseDC(child, dc);
    return original == 0L && changed == RGB(255, 255, 255);
}

static void run(LPSTR mode)
{
    int i, j, np, calc, paint;
    DWORD t0, t1;
    RECT bounds;
    np = !lstrcmpi(mode, "NP");
    calc = !lstrcmpi(mode, "CALC");
    paint = !lstrcmpi(mode, "PAINT");
    phase = "mode";
    if (np) {
        if (!launch("NOTEPAD.EXE", "Notepad", NP_EDIT)) return;
        phase = "edit-geometry";
        GetClientRect(child, &bounds);
        if (bounds.right != 569 || bounds.bottom != 320) return;
        iterations = 1;
        actions = NP_COUNT;
    } else if (calc) {
        if (!launch("CALC.EXE", "SciCalc", CALC_DISPLAY)) return;
        phase = "display-geometry";
        GetClientRect(child, &bounds);
        if (bounds.right != 186 || bounds.bottom != 16) return;
        iterations = CALC_COUNT;
        actions = CALC_COUNT * 9;
    } else if (paint) {
        if (!launch("PBRUSH.EXE C:\\BENCH.BMP", "pbParent", PB_IMAGE)) return;
        phase = "prime";
        if (!primePaint()) return;
        iterations = PB_COUNT;
        actions = PB_COUNT;
    } else if (lstrcmpi(mode, "EMPTY")) return;
    phase = "start";
    trace("ready");
    if (!putFile(startName, "1")) return;
    t0 = GetTickCount();
    if (np) {
        /* The standard edit control handles each character synchronously. */
        for (i = 0; i < NP_COUNT; ++i) {
            SendMessage(child, WM_CHAR, phrase[i % 16], 1L);
            UpdateWindow(child);
        }
    } else if (calc) {
        for (i = 0; i < CALC_COUNT; ++i) {
            /* The standard Calc commands omit physical button animation.
               Every command reaches the real calculator display. */
            for (j = 0; j < 9; ++j) {
                SendMessage(parent, WM_COMMAND, keys[j], 0L);
                UpdateWindow(child);
            }
        }
    } else if (paint) {
        for (i = 0; i < PB_COUNT; ++i) {
            InvalidateRect(child, NULL, FALSE);
            UpdateWindow(child);
        }
    }
    t1 = GetTickCount();
    if (!putFile(stopName, "1")) {phase = "end"; return;}
    elapsed = t1 - t0;
    phase = "validate";
    trace("validating");
    if (np) pass = validateNote();
    else if (calc) pass = validateCalc();
    else if (paint) pass = validatePaint();
    else pass = 1;
    if (pass) phase = "done";
}

/* Single-run mode emits START.MRK / END.MRK / RESULT.TXT.
   ALL uses prefixes N, C, P and E, with RESULT.TXT written last. */
static int sample(LPSTR mode, LPSTR prefix)
{
    actions = iterations = pass = probes = 0;
    elapsed = 0;
    parent = child = NULL;
    observed[0] = 0;
    wsprintf(startName, "C:\\%sSTART.MRK", prefix);
    wsprintf(stopName, "C:\\%sEND.MRK", prefix);
    wsprintf(resultName, "C:\\%sRESULT.TXT", prefix);
    trace(mode);
    run(mode);
    wsprintf(result,
      "MODE=%s\r\nPHASE=%s\r\nGUEST_MS=%lu\r\nITERATIONS=%d\r\nACTIONS=%d\r\n"
      "PROBES=%d\r\nOBSERVED=%s\r\nPASS=%d\r\n",
      mode, (LPSTR)phase, elapsed, iterations, actions, probes, (LPSTR)observed, pass);
    if (!putFile(resultName, result)) return 0;
    return pass;
}

int PASCAL WinMain(HINSTANCE current, HINSTANCE prev, LPSTR cmd, int show)
{
    int ok;
    (void)current; (void)prev; (void)show;
    if (lstrcmpi(cmd, "ALL")) return sample(cmd, "") ? 0 : 1;
    ok = sample("NP", "N");
    if (parent) ShowWindow(parent, SW_HIDE);
    if (!sample("CALC", "C")) ok = 0;
    if (parent) ShowWindow(parent, SW_HIDE);
    if (!sample("PAINT", "P")) ok = 0;
    if (!sample("EMPTY", "E")) ok = 0;
    wsprintf(result, "MODE=ALL\r\nPASS=%d\r\n", ok);
    putFile("C:\\RESULT.TXT", result);
    return ok ? 0 : 1;
}
