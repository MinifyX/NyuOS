// SPDX-License-Identifier: GPL-2.0-or-later
// Was beim Durchspielen echter Programme gefehlt hat: "alltag" prüft es und endet mit 0.
// Unter Windows nur "alltag schonend" starten, sonst überschreibt es dort die Zwischenablage.
// Übersetzt mit Visual Studio 2022:
//
// cl /nologo /O1 /MD /utf-8 /W3 alltag.c /link /Brepro user32.lib comctl32.lib
#define UNICODE
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

#define CHECK(what) do { if (!(what)) { printf("Zeile %d: %s (Fehler %lu)\n", __LINE__, #what, GetLastError()); fflush(stdout); ExitProcess(1); } } while (0)

static int menus, bars, changes, clicks, right_clicks;
static LPARAM place;
static LRESULT CALLBACK proc(HWND window, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_CONTEXTMENU) {
        menus++;
        place = second;
        return 0;
    }
    if (message == WM_SYSCOMMAND && (first & 0xfff0) == SC_KEYMENU) return bars++;
    if (message == WM_NOTIFY && ((NMHDR *)second)->code == NM_CLICK) clicks++;
    if (message == WM_NOTIFY && ((NMHDR *)second)->code == NM_RCLICK) right_clicks++;
    if (message == WM_CLIPBOARDUPDATE) changes++;
    return DefWindowProc(window, message, first, second);
}
static HWND open(void) {
    WNDCLASS class = { 0, proc, 0, 0, GetModuleHandle(NULL), 0, LoadCursor(NULL, IDC_ARROW), (HBRUSH)6, NULL, L"Alltag" };
    CHECK(RegisterClass(&class));
    HWND window = CreateWindow(L"Alltag", L"Alltag", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, NULL, NULL, NULL, NULL);
    CHECK(window && SetForegroundWindow(window));
    return window;
}
static void pump(void) {
    for (MSG message; PeekMessage(&message, NULL, 0, 0, PM_REMOVE); DispatchMessage(&message)) {}
}

static void copy(HWND window, const WCHAR *text) {
    size_t size = 2 * wcslen(text) + 2;
    HGLOBAL block = GlobalAlloc(GMEM_MOVEABLE, size);
    memcpy(GlobalLock(block), text, size);
    GlobalUnlock(block);
    CHECK(OpenClipboard(window) && EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, block) && CloseClipboard());
}
static BOOL holds(HWND window, const WCHAR *text) {
    CHECK(OpenClipboard(window));
    HANDLE block = GetClipboardData(CF_UNICODETEXT);
    BOOL same = block && !wcscmp(GlobalLock(block), text);
    if (block) GlobalUnlock(block);
    CHECK(CloseClipboard());
    return same;
}

// Text geht von einem Programm zum anderen und wieder zurück.
static void test_clipboard(HWND window) {
    WCHAR path[MAX_PATH], line[] = L"alltag zweites";
    STARTUPINFO start = { sizeof start };
    PROCESS_INFORMATION child;
    CHECK(AddClipboardFormatListener(window));
    copy(window, L"Grün, 5 €\r\n");
    DWORD number = GetClipboardSequenceNumber();
    GetModuleFileName(NULL, path, MAX_PATH);
    CHECK(CreateProcess(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &child));
    DWORD code = 99;
    while (MsgWaitForMultipleObjects(1, &child.hProcess, FALSE, 10000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1) pump();
    CHECK(GetExitCodeProcess(child.hProcess, &code) && code == 0);
    // Sein Fenster ist weg, unseres wieder vorn.
    ULONGLONG limit = GetTickCount64() + 5000;
    while (changes < 2 && GetTickCount64() < limit) {
        Sleep(5);
        pump();
    }
    CHECK(changes == 2 && GetClipboardSequenceNumber() != number);
    CHECK(IsClipboardFormatAvailable(CF_TEXT) && holds(window, L"zurück"));
}

static void keys(BYTE shift) {
    BYTE down[256] = { 0 };
    down[VK_SHIFT] = shift;
    CHECK(SetKeyboardState(down));
}
// Das Kontextmenü gibt es auch über die Tastatur, ohne dass sich dabei die Menüleiste meldet.
static void test_keys(HWND window, BOOL gentle) {
    keys(0x80);
    SendMessage(window, WM_SYSKEYDOWN, VK_F10, 0x00440001);
    CHECK(menus == 1 && bars == 0 && place == -1);
    keys(0);
    if (gentle) return; // Windows reagiert nur auf die echte Menütaste.
    SendMessage(window, WM_KEYDOWN, VK_APPS, 0x015d0001);
    CHECK(menus == 1);
    SendMessage(window, WM_KEYUP, VK_APPS, 0xc15d0001);
    CHECK(menus == 2 && bars == 0 && place == -1);
}

// Rechtsklick auf einen Reiter
static void test_tabs(HWND window) {
    InitCommonControls();
    HWND tabs = CreateWindow(WC_TABCONTROL, L"", WS_CHILD | WS_VISIBLE, 0, 0, 300, 100, window, (HMENU)7, NULL, NULL);
    TCITEM item = { TCIF_TEXT };
    item.pszText = L"Reiter";
    CHECK(tabs && TabCtrl_InsertItem(tabs, 0, &item) == 0);
    SendMessage(tabs, WM_RBUTTONDOWN, MK_RBUTTON, MAKELPARAM(12, 12));
    SendMessage(tabs, WM_RBUTTONUP, 0, MAKELPARAM(12, 12));
    CHECK(right_clicks == 1 && clicks == 0);
    DestroyWindow(tabs);
}

// Womit Programme ihre Schriften aussuchen
static void test_fonts(void) {
    NONCLIENTMETRICSW wide = { sizeof wide };
    NONCLIENTMETRICSA narrow = { sizeof narrow };
    LOGFONTW icons;
    CHECK(SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof wide, &wide, 0) && wide.cbSize == sizeof wide);
    CHECK(wide.lfMessageFont.lfHeight < -8 && wide.lfMessageFont.lfFaceName[0] && wide.lfCaptionFont.lfHeight < -8);
    CHECK(wide.iMenuHeight > 0 && wide.iScrollWidth == GetSystemMetrics(SM_CXVSCROLL) && wide.iPaddedBorderWidth >= 0);
    CHECK(SystemParametersInfoA(SPI_GETNONCLIENTMETRICS, sizeof narrow, &narrow, 0));
    CHECK(narrow.lfStatusFont.lfHeight == wide.lfStatusFont.lfHeight && narrow.lfStatusFont.lfFaceName[0]);
    wide.cbSize = 77;
    CHECK(!SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof wide, &wide, 0));
    CHECK(SystemParametersInfoW(SPI_GETICONTITLELOGFONT, sizeof icons, &icons, 0) && icons.lfHeight < -8);
}

int main(int count, char **arguments) {
    HWND window = open();
    pump();
    BOOL gentle = count > 1 && !strcmp(arguments[1], "schonend");
    if (count > 1 && !gentle) {
        CHECK(holds(window, L"Grün, 5 €\r\n"));
        copy(window, L"zurück");
        DestroyWindow(window);
        return 0;
    }
    if (!gentle) test_clipboard(window);
    test_keys(window, gentle);
    test_tabs(window);
    test_fonts();
    DestroyWindow(window);
    printf("Alltag geprüft\n");
    return 0;
}
