// SPDX-License-Identifier: GPL-2.0-or-later
// Funktionen, die Firefox und sein Setup brauchen. Endet mit der Zahl der Stellen, an denen etwas anders ist als unter Windows.
// Übersetzt mit Visual Studio 2022, für 64 und 32 Bit:
//
// cl /nologo /O1 /MD /utf-8 /W3 browser.c /link /Brepro user32.lib gdi32.lib ole32.lib oleaut32.lib uuid.lib ws2_32.lib advapi32.lib shlwapi.lib pathcch.lib
#define UNICODE
#define COBJMACROS
#include <winsock2.h>
#include <ws2spi.h>
#include <windows.h>
#include <olectl.h>
#include <pathcch.h>
#include <shlwapi.h>
#include <stdio.h>

static int wrong;
#define CHECK(what) do { SetLastError(0); if (!(what)) { printf("Zeile %d: %s (Fehler %lu)\n", __LINE__, #what, GetLastError()); fflush(stdout); wrong++; } } while (0)
#define FAILS(what, error) CHECK(!(what) && GetLastError() == (error))
#define WIDE (sizeof(void *) == 8)

static void classes(void) {
    WNDCLASS class = { CS_DBLCLKS, DefWindowProc, 8, 0, GetModuleHandle(NULL), 0, 0, (HBRUSH)6, NULL, L"Browser" }, seen;
    CHECK(RegisterClass(&class));
    HWND window = CreateWindow(L"Browser", L"", WS_POPUP, 0, 0, 9, 9, NULL, NULL, class.hInstance, NULL);
    HWND field = CreateWindow(L"STATIC", L"", WS_POPUP, 0, 0, 9, 9, NULL, NULL, class.hInstance, NULL);
    CHECK(window && field);
    CHECK(GetClassInfo(class.hInstance, L"Browser", &seen) && seen.cbClsExtra == 8);
    CHECK(GetClassLong(window, GCL_STYLE) == CS_DBLCLKS && GetClassLong(window, GCL_CBCLSEXTRA) == 8);
    CHECK(SetClassLong(window, GCL_STYLE, CS_DBLCLKS | CS_NOCLOSE) == CS_DBLCLKS && GetClassLong(window, GCL_STYLE) == (CS_DBLCLKS | CS_NOCLOSE));
    if (WIDE) {
        FAILS(GetClassLong(window, -10), ERROR_INVALID_INDEX);
        FAILS(SetClassLong(window, -24, 1), ERROR_INVALID_INDEX);
    } else {
        CHECK(SetClassLong(window, -10, 7) == 6 && GetClassLong(window, -10) == 7);
    }
    CHECK(SetClassLong(window, 4, 0x12345678) == 0 && GetClassLong(window, 4) == 0x12345678 && GetClassWord(window, 6) == 0x1234);
    FAILS(GetClassLong(window, 5), ERROR_INVALID_INDEX);
    FAILS(GetClassWord(window, 8), ERROR_INVALID_INDEX);
    FAILS(GetClassWord(window, GCL_STYLE), ERROR_INVALID_INDEX);
    CHECK(GetClassWord(window, GCW_ATOM) == GetClassLong(window, GCW_ATOM));
    FAILS(SetClassLong(window, GCL_CBCLSEXTRA, 9), ERROR_INVALID_PARAMETER);
    FAILS(SetClassLong(window, GCW_ATOM, 9), ERROR_INVALID_PARAMETER);
    CHECK(SetClassLong(field, GCL_STYLE, GetClassLong(field, GCL_STYLE) | CS_DROPSHADOW) && GetClassLong(field, GCL_STYLE) & CS_DROPSHADOW);
    FAILS(SetClassLong((HWND)77, GCL_STYLE, 0), ERROR_INVALID_WINDOW_HANDLE);
    DestroyWindow(field);
    DestroyWindow(window);
}
struct info { BITMAPINFOHEADER head; DWORD colors[256]; };
static struct info header(int width, int height, int depth) {
    struct info info = { { 40, width, height, 1, (WORD)depth } };
    return info;
}
// Bilder in den Formaten der Programme: anlegen, hineinzeichnen, auslesen
static void bitmaps(void) {
    static const int DEPTHS[] = { 1, 4, 8, 16, 24, 32 }, STRIDES[] = { 4, 4, 8, 12, 16, 20 }, KINDS[] = { 0, 0, 0, 3, 0, 3 }, COUNTS[] = { 2, 16, 256, 0, 0, 0 };
    HDC dc = CreateCompatibleDC(NULL);
    BYTE *bits, got[256];
    for (int i = 0; i < 6; i++) {
        struct info info = header(5, 3, DEPTHS[i]);
        info.colors[1] = 0x4090e0;
        HBITMAP bitmap = CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, NULL, 0);
        CHECK(bitmap && bits);
        DIBSECTION seen;
        CHECK(GetObject(bitmap, 10, &seen) == 0 && GetObject(bitmap, sizeof(BITMAP), &seen) == sizeof(BITMAP) && GetObject(bitmap, 200, &seen) == sizeof(DIBSECTION));
        CHECK(seen.dsBm.bmBitsPixel == DEPTHS[i] && seen.dsBm.bmWidthBytes == STRIDES[i] && seen.dsBm.bmBits == bits && seen.dsBmih.biClrUsed == (DWORD)COUNTS[i]);
        CHECK(seen.dsBitfields[0] == (DWORD)(DEPTHS[i] == 16 ? 0x7c00 : 0) && !seen.dshSection);
        HGDIOBJ old = SelectObject(dc, bitmap);
        SetPixel(dc, 1, 2, RGB(0x40, 0x90, 0xe0));
        GdiFlush();
        static const BYTE FIRST[6][8] = { { 0x40 }, { 1 }, { 0, 1 }, { 0, 0, 0x5c, 0x22 }, { 0, 0, 0, 0xe0, 0x90, 0x40 }, { 0, 0, 0, 0, 0xe0, 0x90, 0x40 } };
        CHECK(!memcmp(bits, FIRST[i], 8));
        CHECK(GetPixel(dc, 1, 2) == (COLORREF)(DEPTHS[i] == 16 ? 0xe79442 : 0xe09040));
        // Was das Programm selbst schreibt, sieht auch GDI, und andere Punkte derselben Zeile bleiben, wie sie sind.
        memset(bits, 0xff, STRIDES[i]);
        SetPixel(dc, 0, 2, 0);
        GdiFlush();
        CHECK(bits[STRIDES[i] - 1] == 0xff);
        SelectObject(dc, old);
        struct info native = header(0, 0, 0);
        CHECK(GetDIBits(dc, bitmap, 0, 0, NULL, (BITMAPINFO *)&native, 0) == 1);
        CHECK(native.head.biWidth == 5 && native.head.biHeight == 3 && native.head.biBitCount == DEPTHS[i] && native.head.biCompression == (DWORD)KINDS[i]
            && native.head.biSizeImage == 3 * (DWORD)STRIDES[i] && native.head.biClrUsed == (DWORD)COUNTS[i]);
        CHECK(GetDIBits(dc, bitmap, 0, 0, NULL, (BITMAPINFO *)&native, 0) == 1 && native.head.biClrUsed == 0);
        CHECK(DEPTHS[i] != 32 || native.colors[0] == 0xff0000 && native.colors[2] == 0xff);
        DeleteObject(bitmap);
    }
    struct info info = header(5, 3, 24);
    HBITMAP bitmap = CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, NULL, 0);
    for (int i = 0; i < 48; i++)
        bits[i] = (BYTE)(i * 5);
    // Jede Tiefe in jede andere: erste Zeile, also die unterste
    static const BYTE ROWS[6][8] = { { 0, 0, 0, 0, 0x18 }, { 0, 0, 0x30, 0, 0x77 }, { 0, 0x49, 0x51, 0x52, 0x52 }, { 0, 4, 0x41, 0x0c, 0x83 }, { 0, 5, 10, 15, 20, 25, 30, 35 }, { 0, 5, 10, 0, 15, 20, 25 } };
    for (int i = 0; i < 6; i++) {
        info = header(5, 3, DEPTHS[i]);
        CHECK(GetDIBits(dc, bitmap, 0, 3, got, (BITMAPINFO *)&info, 0) == 3 && info.head.biSizeImage == 3 * (DWORD)STRIDES[i]);
        // Bei 256 Farben rundet Windows dunkle Töne über eine eigene Tabelle. NyuOS nimmt dort die nächste Farbe.
        if (DEPTHS[i] == 8 ? got[0] || got[3] != 0x52 || got[4] != 0x52 : memcmp(got, ROWS[i], 5)) {
            printf("Tiefe %d: %02x %02x %02x %02x %02x\n", DEPTHS[i], got[0], got[1], got[2], got[3], got[4]);
            CHECK(0);
        }
        CHECK(info.colors[1] == (DWORD)(i == 0 ? 0xffffff : i < 3 ? 0x800000 : 0));
        CHECK(i != 2 || info.colors[9] == 0xa6caf0 && info.colors[246] == 0xfffbf0);
    }
    // Größer oder kleiner als das Bild, von oben und ab einer Zeile
    static const struct { int width, height, start, lines, found; BYTE first, second; } PARTS[] = {
        { 5, 5, 0, 9, 3, 0, 0 }, { 5, 5, 2, 9, 3, 0, 15 }, { 5, -3, 0, 9, 3, 160, 175 }, { 5, -3, 1, 9, 2, 160, 175 }, { 5, -3, 0, 1, 1, 0, 15 }, { 3, 2, 0, 9, 2, 80, 95 } };
    for (int i = 0; i < 6; i++) {
        info = header(PARTS[i].width, PARTS[i].height, 32);
        CHECK(GetDIBits(dc, bitmap, PARTS[i].start, PARTS[i].lines, got, (BITMAPINFO *)&info, 0) == PARTS[i].found && got[0] == PARTS[i].first && got[4] == PARTS[i].second);
    }
    DeleteObject(bitmap);
    // Gibt es nicht
    info = header(5, 3, 24);
    info.head.biCompression = 3;
    CHECK(!CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, NULL, 0) && !bits);
    info = header(5, 3, 2);
    CHECK(!CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, NULL, 0));
    // In geteiltem Speicher
    HANDLE section = CreateFileMapping(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL);
    BYTE *view = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
    info = header(8, -8, 32);
    CHECK(section && view && !CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, section, 2));
    FAILS(CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, section, 3844), ERROR_INVALID_PARAMETER);
    bitmap = CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, section, 3840);
    DIBSECTION seen;
    CHECK(bitmap && ((UINT_PTR)bits & 0xffff) == 3840 && GetObject(bitmap, sizeof seen, &seen) && seen.dshSection == section && seen.dsOffset == 3840 && seen.dsBmih.biHeight == 8);
    HGDIOBJ old = SelectObject(dc, bitmap);
    SetPixel(dc, 1, 0, 0x332211);
    GdiFlush();
    CHECK((*(DWORD *)(view + 3844) & 0xffffff) == 0x112233);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    UnmapViewOfFile(view);
    CloseHandle(section);
    // Farbtafel
    info = header(5, 3, 8);
    for (int i = 0; i < 256; i++)
        info.colors[i] = i * 0x10101;
    bitmap = CreateDIBSection(NULL, (BITMAPINFO *)&info, 0, (void **)&bits, NULL, 0);
    old = SelectObject(dc, bitmap);
    DWORD set[] = { 0x60504, 0x90807, 0xc0b0a }, colors[5];
    CHECK(SetDIBColorTable(dc, 1, 3, (RGBQUAD *)set) == 3 && GetDIBColorTable(dc, 0, 5, (RGBQUAD *)colors) == 5);
    CHECK(colors[0] == 0 && colors[1] == set[0] && colors[3] == set[2] && colors[4] == 0x40404 && GetDIBColorTable(dc, 254, 5, (RGBQUAD *)colors) == 2);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
static void store(const WCHAR *name, const void *data, DWORD size) {
    HANDLE file = CreateFile(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CHECK(file != INVALID_HANDLE_VALUE && WriteFile(file, data, size, &size, NULL));
    CloseHandle(file);
}
// Bilder aus Dateien, mit LoadImage und als IPicture
static void files(void) {
    WCHAR folder[MAX_PATH], path[MAX_PATH + 20], url[MAX_PATH + 30];
    CHECK(GetTempPath(MAX_PATH, folder));
    lstrcpy(path, folder), lstrcat(path, L"nyu-bild.bmp");
    HDC dc = CreateCompatibleDC(NULL);
#pragma pack(push, 2)
    struct { BITMAPFILEHEADER file; BITMAPINFOHEADER head; BYTE bits[48]; } plain = { { 0x4d42, 102, 0, 0, 54 }, { 40, 5, 3, 1, 24 } };
    struct { BITMAPFILEHEADER file; BITMAPCOREHEADER head; BYTE bits[48]; } old = { { 0x4d42, 74, 0, 0, 26 }, { 12, 5, 3, 1, 24 } };
    struct { BITMAPFILEHEADER file; BITMAPINFOHEADER head; DWORD colors[256]; BYTE bits[18]; } packed = { { 0x4d42, 1096, 0, 0, 1078 }, { 40, 5, 3, 1, 8, 1, 18 } };
#pragma pack(pop)
    for (int i = 0; i < 48; i++)
        plain.bits[i] = old.bits[i] = (BYTE)(i * 5);
    for (int i = 0; i < 256; i++)
        packed.colors[i] = i * 0x10101;
    memcpy(packed.bits, "\5\11\0\0\2\7\3\10\0\0\0\3\1\2\3\0\0\1", 18);
    for (int kind = 0; kind < 3; kind++) {
        if (kind == 0) store(path, &plain, 102);
        if (kind == 1) store(path, &old, 74);
        if (kind == 2) store(path, &packed, 1096);
        for (int form = 0; form < 4; form++) {
            int width = form & 1 ? 10 : 0, height = form & 1 ? 6 : 0;
            HBITMAP bitmap = LoadImage(NULL, path, IMAGE_BITMAP, width, height, LR_LOADFROMFILE | (form & 2 ? LR_CREATEDIBSECTION : 0));
            BITMAP seen;
            CHECK(bitmap && GetObject(bitmap, sizeof seen, &seen));
            CHECK(seen.bmWidth == (width ? 10 : 5) && seen.bmHeight == (width ? 6 : 3) && seen.bmBitsPixel == (form & 2 ? kind == 2 ? 8 : 24 : 32) && !seen.bmBits == !(form & 2));
            HGDIOBJ before = SelectObject(dc, bitmap);
            CHECK(GetPixel(dc, 0, height ? 5 : 2) == (COLORREF)(kind == 2 ? 0x90909 : 0x50a) || GetPixel(dc, 0, height ? 5 : 2) == 0x00050a);
            CHECK(GetPixel(dc, height ? 3 : 1, 0) == (COLORREF)(kind == 2 ? 0x20202 : 0xafb4b9));
            SelectObject(dc, before);
            DeleteObject(bitmap);
        }
    }
    store(path, &plain, 102);
    IPicture *picture = NULL;
    OLE_HANDLE handle;
    OLE_XSIZE_HIMETRIC width;
    OLE_YSIZE_HIMETRIC height;
    SHORT type;
    BITMAP seen;
    CHECK(OleLoadPicturePath(path, NULL, 0, 0, &IID_IPicture, (void **)&picture) == S_OK);
    CHECK(IPicture_get_Handle(picture, &handle) == S_OK && GetObject((HBITMAP)(LONG_PTR)(int)handle, sizeof seen, &seen) && seen.bmBitsPixel == 24 && seen.bmBits);
    CHECK(IPicture_get_Width(picture, &width) == S_OK && IPicture_get_Height(picture, &height) == S_OK && width == 132 && height == 79);
    CHECK(IPicture_get_Type(picture, &type) == S_OK && type == PICTYPE_BITMAP && IPicture_Release(picture) == 0);
    lstrcpy(url, L"file:///"), lstrcat(url, path);
    CHECK(OleLoadPicturePath(url, NULL, 0, 0, &IID_IPicture, (void **)&picture) == S_OK && IPicture_Release(picture) == 0);
    CHECK(OleLoadPicturePath(L"nyu-bild.bmp", NULL, 0, 0, &IID_IPicture, (void **)&picture) == 0x800c000d && !picture);
    // Beschädigt, abgeschnitten, nicht da
    store(path, "quatsch", 7);
    CHECK(!LoadImage(NULL, path, IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE) && !LoadImage(NULL, path, IMAGE_ICON, 0, 0, LR_LOADFROMFILE));
    CHECK(OleLoadPicturePath(path, NULL, 0, 0, &IID_IPicture, (void **)&picture) == E_FAIL);
    store(path, &plain, 74);
    CHECK(!LoadImage(NULL, path, IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE));
    CHECK(DeleteFile(path));
    FAILS(LoadImage(NULL, path, IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE), ERROR_FILE_NOT_FOUND);
    CHECK(OleLoadPicturePath(path, NULL, 0, 0, &IID_IPicture, (void **)&picture) == 0x800c0005);
    DeleteDC(dc);
}
// Ein Dialog mit eigener Funktion: Das Setup von Firefox hängt sich schon während WM_INITDIALOG davor.
static WNDPROC before;
static int asked, passed;
static INT_PTR CALLBACK ahead(HWND window, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_USER + 8)
        passed++;
    return CallWindowProc(before, window, message, first, second);
}
static INT_PTR CALLBACK dialog(HWND window, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_INITDIALOG) {
        CHECK(second == 1234 && GetWindowLongPtr(window, DWLP_DLGPROC) == (LONG_PTR)dialog);
        before = (WNDPROC)SetWindowLongPtr(window, DWLP_DLGPROC, (LONG_PTR)ahead);
        CHECK(before == (WNDPROC)dialog && SetWindowLongPtr(window, DWLP_USER, 77) == 0);
    }
    if (message == WM_USER + 8) {
        asked++;
        SetWindowLongPtr(window, DWLP_MSGRESULT, -5);
        return first;
    }
    return FALSE;
}
static void dialogs(void) {
    WNDCLASS class;
    CHECK(GetClassInfo(NULL, WC_DIALOG, &class) && class.cbWndExtra == DLGWINDOWEXTRA);
    CHECK(DWLP_DLGPROC == sizeof(void *) && DWLP_USER == 2 * sizeof(void *));
    struct { DLGTEMPLATE head; WORD rest[8]; } template = { { WS_POPUP | WS_CAPTION, 0, 0, 0, 0, 100, 50 } };
    HWND window = CreateDialogIndirectParam(NULL, &template.head, NULL, dialog, 1234);
    CHECK(window && GetWindowLongPtr(window, DWLP_DLGPROC) == (LONG_PTR)ahead);
    CHECK(SendMessage(window, WM_USER + 8, 1, 0) == -5 && SendMessage(window, WM_USER + 8, 0, 0) == 0 && asked == 2 && passed == 2);
    CHECK(GetWindowLongPtr(window, DWLP_USER) == 77 && GetWindowLongPtr(window, DWLP_DLGPROC) == (LONG_PTR)ahead);
    CHECK(DestroyWindow(window));
}
/* Gesperrte Teile einer Datei, über zwei Öffnungen im selben Prozess */
static void locks(void) {
    WCHAR path[MAX_PATH];
    char data[16] = "0123456789abcde";
    OVERLAPPED at = { 0 };
    DWORD count;
    CHECK(GetTempPath(MAX_PATH - 20, path) && lstrcat(path, L"nyu-sperre.bin"));
    HANDLE a = CreateFile(path, GENERIC_READ | GENERIC_WRITE, 3, NULL, CREATE_ALWAYS, 0, NULL);
    HANDLE b = CreateFile(path, GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    CHECK(a != INVALID_HANDLE_VALUE && b != INVALID_HANDLE_VALUE && WriteFile(a, data, 16, &count, NULL));
    CHECK(LockFile(a, 0, 0, 4, 0));
    FAILS(LockFile(b, 2, 0, 4, 0), ERROR_LOCK_VIOLATION);
    FAILS(LockFile(a, 2, 0, 4, 0), ERROR_LOCK_VIOLATION);
    CHECK(LockFile(b, 4, 0, 4, 0));
    CHECK(SetFilePointer(b, 0, NULL, FILE_BEGIN) == 0);
    FAILS(ReadFile(b, data, 4, &count, NULL), ERROR_LOCK_VIOLATION);
    FAILS(WriteFile(b, data, 4, &count, NULL), ERROR_LOCK_VIOLATION);
    CHECK(SetFilePointer(a, 0, NULL, FILE_BEGIN) == 0 && ReadFile(a, data, 4, &count, NULL) && count == 4);
    FAILS(WriteFile(a, data, 1, &count, NULL), ERROR_LOCK_VIOLATION);
    FAILS(UnlockFile(a, 0, 0, 3, 0), ERROR_NOT_LOCKED);
    FAILS(UnlockFile(b, 0, 0, 4, 0), ERROR_NOT_LOCKED);
    CHECK(UnlockFile(a, 0, 0, 4, 0) && UnlockFile(b, 4, 0, 4, 0));
    /* Geteilt: Lesen dürfen alle, schreiben niemand, auch nicht wer sie hält. */
    CHECK(LockFileEx(a, LOCKFILE_FAIL_IMMEDIATELY, 0, 8, 0, &at) && LockFileEx(b, LOCKFILE_FAIL_IMMEDIATELY, 0, 8, 0, &at));
    FAILS(LockFileEx(b, LOCKFILE_FAIL_IMMEDIATELY | LOCKFILE_EXCLUSIVE_LOCK, 0, 8, 0, &at), ERROR_LOCK_VIOLATION);
    CHECK(SetFilePointer(a, 0, NULL, FILE_BEGIN) == 0);
    FAILS(WriteFile(a, data, 1, &count, NULL), ERROR_LOCK_VIOLATION);
    CHECK(SetFilePointer(b, 0, NULL, FILE_BEGIN) == 0 && ReadFile(b, data, 4, &count, NULL));
    CHECK(UnlockFileEx(a, 0, 8, 0, &at));
    FAILS(UnlockFileEx(a, 0, 8, 0, &at), ERROR_NOT_LOCKED);
    CHECK(UnlockFileEx(b, 0, 8, 0, &at));
    /* Ohne Länge, hinter dem Ende und zu weit hinten */
    CHECK(LockFile(a, 8, 0, 0, 0) && LockFile(b, 8, 0, 1, 0) && UnlockFile(a, 8, 0, 0, 0) && UnlockFile(b, 8, 0, 1, 0));
    CHECK(LockFile(a, 100, 0, 5, 0) && LockFile(a, 0, 0x80000000, 5, 0));
    FAILS(LockFile(a, 0xffffffff, 0xffffffff, 5, 0), ERROR_INVALID_LOCK_RANGE);
    FAILS(LockFileEx(a, 3, 1, 8, 0, &at), ERROR_INVALID_PARAMETER);
    /* Mit der Datei gehen ihre Sperren. */
    CHECK(CloseHandle(a) && LockFile(b, 100, 0, 5, 0) && CloseHandle(b) && DeleteFile(path));
}
/* Zeitgeber: einmal, immer wieder und abgesagt */
static void timers(void) {
    LARGE_INTEGER soon = { .QuadPart = -200000 }, never = { .QuadPart = -600000000 };
    HANDLE timer = CreateWaitableTimer(NULL, FALSE, L"nyu-zeitgeber"), same = OpenWaitableTimer(TIMER_ALL_ACCESS, FALSE, L"nyu-zeitgeber");
    CHECK(timer && same && WaitForSingleObject(timer, 0) == WAIT_TIMEOUT);
    CHECK(SetWaitableTimer(timer, &soon, 0, NULL, NULL, FALSE) && WaitForSingleObject(same, 5000) == WAIT_OBJECT_0);
    CHECK(WaitForSingleObject(timer, 60) == WAIT_TIMEOUT);
    CHECK(SetWaitableTimer(timer, &soon, 20, NULL, NULL, FALSE));
    for (int i = 0; i < 3; i++)
        CHECK(WaitForSingleObject(timer, 5000) == WAIT_OBJECT_0);
    CHECK(CancelWaitableTimer(timer) && SetWaitableTimer(timer, &never, 0, NULL, NULL, FALSE) && WaitForSingleObject(timer, 60) == WAIT_TIMEOUT);
    FAILS(SetWaitableTimer(timer, &soon, -1, NULL, NULL, FALSE), ERROR_INVALID_PARAMETER);
    CHECK(CloseHandle(timer) && CloseHandle(same));
    HANDLE kept = CreateWaitableTimerEx(NULL, NULL, CREATE_WAITABLE_TIMER_MANUAL_RESET, TIMER_ALL_ACCESS);
    CHECK(kept && SetWaitableTimer(kept, &soon, 0, NULL, NULL, FALSE) && WaitForSingleObject(kept, 5000) == 0 && WaitForSingleObject(kept, 0) == 0);
    CHECK(CloseHandle(kept));
    HANDLE thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, GetCurrentThreadId());
    CHECK(thread && GetThreadId(thread) == GetCurrentThreadId() && WaitForSingleObject(thread, 0) == WAIT_TIMEOUT && CloseHandle(thread));
    FAILS(OpenThread(SYNCHRONIZE, FALSE, 0x7ffffff0), ERROR_INVALID_PARAMETER);
}
static WCHAR locale[20];
static BOOL CALLBACK found(LPWSTR name, DWORD flags, LPARAM value) {
    lstrcat(lstrcat(locale, value == 5 ? L"!" : lstrcmp(name, L"de-DE") ? L"" : name), L"");
    return value != 5;
}
static void little(void) {
    ULONGLONG first, second;
    void *places[8];
    UINT32 length = 0;
    CHECK(QueryUnbiasedInterruptTime(&first) && (Sleep(20), QueryUnbiasedInterruptTime(&second)) && second > first && second - first < 50000000);
    CHECK(!IsBadReadPtr(&first, 8) && IsBadReadPtr((void *)16, 4) && !IsBadReadPtr(NULL, 0));
    CHECK(GetProcessHeaps(0, NULL) >= 1 && GetProcessHeaps(8, places) >= 1);
    CHECK(EnumSystemLocalesEx(found, LOCALE_WINDOWS, 5, NULL) && EnumSystemLocalesEx(found, LOCALE_SPECIFICDATA, 0, NULL));
    CHECK(EnumSystemLocalesEx(found, LOCALE_NEUTRALDATA, 0, NULL) && !lstrcmp(locale, L"!de-DE"));
    LONG(WINAPI *package)(UINT32 *, WCHAR *) = (void *)GetProcAddress(GetModuleHandle(L"kernel32"), "GetCurrentPackageFullName");
    CHECK(package && package(&length, NULL) == APPMODEL_ERROR_NO_PACKAGE);
    CHECK(CaptureStackBackTrace(0, 8, places, NULL) >= 1 && (char *)places[0] > (char *)little && (char *)places[0] < (char *)little + 4096);
}
static BOOL same_path(LPCWSTR from, LPCWSTR wanted) {
    WCHAR to[80] = L"alt";
    HRESULT result = PathCchCanonicalize(to, 80, from);
    if (result == S_OK && !lstrcmp(to, wanted))
        return TRUE;
    wprintf(L"%ls: %lx %ls statt %ls\n", from, result, to, wanted);
    return FALSE;
}
static void paths(void) {
    WCHAR text[80], device[80];
    CHECK(same_path(L"C:\\a\\..\\b", L"C:\\b") && same_path(L"C:\\a\\.\\b\\", L"C:\\a\\b\\") && same_path(L"C:\\..\\..\\x", L"C:\\x"));
    CHECK(same_path(L"a\\..\\b", L"\\b") && same_path(L"", L"\\") && same_path(L"C:", L"C:\\") && same_path(L"C:\\a.", L"C:\\a"));
    CHECK(same_path(L"\\\\?\\C:\\x\\..\\y", L"C:\\y") && same_path(L"\\\\?\\UNC\\s\\t\\x", L"\\\\s\\t\\x") && same_path(L"C:/a/../b", L"C:/a/../b"));
    CHECK(PathCchCanonicalize(text, 4, L"C:\\ab") == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && !*text);
    CHECK(GetVolumePathName(L"C:\\Windows\\win.ini", text, 80) && !lstrcmpi(text, L"C:\\"));
    CHECK(QueryDosDevice(L"C:", device, 80) > 0 && *device == '\\');
    CHECK(GetSystemWindowsDirectory(text, 80) == 10 && !lstrcmpi(text, L"C:\\Windows"));
    struct { USHORT length, most; PWSTR text; } full;
    PWSTR part;
    void *relative[4];
    LONG(WINAPI *native)(PCWSTR, void *, PWSTR *, void *) = (void *)GetProcAddress(GetModuleHandle(L"ntdll"), "RtlDosPathNameToNtPathName_U_WithStatus");
    CHECK(native && native(L"C:\\a/b\\..\\c.txt", &full, &part, relative) == 0 && !lstrcmp(full.text, L"\\??\\C:\\a\\c.txt") && !lstrcmp(part, L"c.txt"));
    CHECK(full.length == 2 * lstrlen(full.text) && full.most == full.length + 2 && HeapFree(GetProcessHeap(), 0, full.text));
    CHECK(native(L"C:\\a\\", &full, &part, NULL) == 0 && !part && HeapFree(GetProcessHeap(), 0, full.text));
    CHECK(native(L"", &full, NULL, NULL) == (LONG)0xc0000033);
}
static void machine(void) {
    SYSTEM_POWER_STATUS power;
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION parts[64];
    DWORD size = 0, old = 9, cores = 0;
    GROUP_AFFINITY group;
    CHECK(GetSystemPowerStatus(&power));
    FAILS(GetLogicalProcessorInformation(NULL, &size), ERROR_INSUFFICIENT_BUFFER);
    CHECK(size && size % sizeof(*parts) == 0 && size <= sizeof(parts) && GetLogicalProcessorInformation(parts, &size));
    for (DWORD i = 0; i < size / sizeof(*parts); i++)
        cores += parts[i].Relationship == RelationProcessorCore;
    SYSTEM_INFO system;
    GetSystemInfo(&system);
    CHECK(cores >= 1 && cores <= system.dwNumberOfProcessors);
    CHECK(GetThreadGroupAffinity(GetCurrentThread(), &group) && group.Mask && !group.Group);
    CHECK(SetThreadErrorMode(SEM_FAILCRITICALERRORS, &old) && GetThreadErrorMode() == SEM_FAILCRITICALERRORS && SetThreadErrorMode(old, &size) && size == SEM_FAILCRITICALERRORS);
    FAILS(SetThreadErrorMode(0x100, NULL), ERROR_INVALID_PARAMETER);
    WCHAR name[64];
    size = 0;
    FAILS(GetComputerNameEx(ComputerNameDnsHostname, NULL, &size), ERROR_MORE_DATA);
    CHECK(size > 1 && size < 64 && GetComputerNameEx(ComputerNameDnsHostname, name, &size) && size == (DWORD)lstrlen(name));
    CHECK(IsOS(OS_ANYSERVER) == FALSE && IsOS(0) == FALSE && IsOS(OS_WOW6432) == !WIDE);
    char *page = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_READWRITE);
    CHECK(page && VirtualAlloc(page, 4096, MEM_COMMIT, PAGE_READWRITE) && VirtualLock(page, 4096));
    FAILS(VirtualLock(page + 4096, 4096), ERROR_NOACCESS);
    CHECK(VirtualFree(page, 0, MEM_RELEASE));
}
static void language(void) {
    WCHAR text[40];
    NUMBERFMT look = { 2, 1, 3, L",", L".", 1 };
    CHECK(LocaleNameToLCID(L"de-DE", 0) == 0x407 && LocaleNameToLCID(L"en-US", 0) == 0x409 && LocaleNameToLCID(L"DE-de", 0) == 0x407);
    CHECK(LCIDToLocaleName(0x407, text, 40, 0) == 6 && !lstrcmp(text, L"de-DE") && LCIDToLocaleName(0x409, NULL, 0, 0) == 6);
    FAILS(LCIDToLocaleName(0x407, text, 3, 0), ERROR_INSUFFICIENT_BUFFER);
    CHECK(ResolveLocaleName(L"de-DE", text, 40) == 6 && !lstrcmp(text, L"de-DE"));
    CHECK(GetNumberFormatEx(L"de-DE", 0, L"-1234567.895", &look, text, 40) && !lstrcmp(text, L"-1.234.567,90"));
    CHECK(GetNumberFormatEx(L"de-DE", 0, L"0.5", &look, NULL, 0) == 5);
    FAILS(GetNumberFormatEx(L"de-DE", 0, L"0.5", &look, text, 3), ERROR_INSUFFICIENT_BUFFER);
    CHECK(GetGeoInfo(94, GEO_ISO2, text, 40, 0) == 3 && !lstrcmp(text, L"DE"));
}
static void signals(void) {
    HANDLE event = CreateEvent(NULL, FALSE, FALSE, NULL), other = CreateMutex(NULL, TRUE, NULL), pool = CreateSemaphore(NULL, 0, 2, NULL);
    CHECK(SignalObjectAndWait(event, event, 1000, FALSE) == WAIT_OBJECT_0 && WaitForSingleObject(event, 0) == WAIT_TIMEOUT);
    CHECK(SignalObjectAndWait(other, event, 0, FALSE) == WAIT_TIMEOUT && SignalObjectAndWait(pool, pool, 1000, FALSE) == WAIT_OBJECT_0);
    CHECK(SignalObjectAndWait(other, event, 0, FALSE) == WAIT_FAILED && GetLastError() == ERROR_NOT_OWNER);
    CloseHandle(event), CloseHandle(other), CloseHandle(pool);
}
static void providers(void) {
    GUID guid;
    WCHAR path[80];
    WSAPROTOCOL_INFOW list[40];
    DWORD size = 0;
    int error = 0, length = 80, tcp[] = { IPPROTO_TCP, 0 };
    WSADATA data;
    CHECK(!WSAStartup(MAKEWORD(2, 2), &data));
    CHECK(WSCEnumProtocols(tcp, NULL, &size, &error) == SOCKET_ERROR && error == WSAENOBUFS && size && size <= sizeof(list));
    CHECK(WSCEnumProtocols(tcp, list, &size, &error) >= 1 && list[0].iProtocol == IPPROTO_TCP);
    guid = list[0].ProviderId;
    CHECK(WSCGetProviderPath(&guid, path, &length, &error) == 0 && !lstrcmpi(path, L"%SystemRoot%\\system32\\mswsock.dll"));
    guid.Data1++;
    CHECK(WSCGetProviderPath(&guid, path, &length, &error) == SOCKET_ERROR && error == WSAEINVAL);
    WSACleanup();
}
int main(void) {
    classes();
    dialogs();
    bitmaps();
    files();
    locks();
    timers();
    little();
    paths();
    machine();
    language();
    signals();
    providers();
    return wrong;
}
