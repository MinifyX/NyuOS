// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft, was Texteditoren wie Notepad++ zusätzlich brauchen: Dateidialog als COM-Objekt, Hooks, WM_PRINT,
// viele überlappende Steuerelemente, Tooltips, Schieberegler, INI-Dateien, Threadpool und mehr.
// Übersetzt mit `sh editorhilfen.sh`.
#define UNICODE
#define COBJMACROS
#define CINTERFACE
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#define CHECK(x) do { if (!(x)) { printf("%d: %s\n", __LINE__, #x); fflush(stdout); ExitProcess(1); } } while (0)
#define FOLDER L"C:\\Benutzer\\Nutzer\\Editor"

static HWND window;

// ---- Dateidialog ----

static char events[400];
static int refuse_ok, overwrite;
static IFileDialog *current;
static IFileDialogCustomize *custom;

static HRESULT STDMETHODCALLTYPE ev_query(IFileDialogEvents *, REFIID, void **);
static ULONG STDMETHODCALLTYPE ev_hold(void *this) { return ++((long *)this)[2]; }
static ULONG STDMETHODCALLTYPE ev_release(void *this) { return --((long *)this)[2]; }
static HRESULT STDMETHODCALLTYPE ev_ok(IFileDialogEvents *this, IFileDialog *dialog) {
    IShellItem *item = NULL;
    PWSTR path = NULL;
    CHECK(dialog == current && IFileDialog_GetResult(dialog, &item) == S_OK);
    CHECK(IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &path) == S_OK && wcsstr(path, FOLDER));
    CoTaskMemFree(path);
    IShellItem_Release(item);
    strcat(events, "o");
    return refuse_ok-- > 0 ? S_FALSE : S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_changing(IFileDialogEvents *this, IFileDialog *dialog, IShellItem *item) {
    PWSTR name = NULL;
    CHECK(IShellItem_GetDisplayName(item, SIGDN_NORMALDISPLAY, &name) == S_OK);
    strcat(events, "<");
    BOOL locked = !wcscmp(name, L"Gesperrt");
    CoTaskMemFree(name);
    return locked ? E_ACCESSDENIED : S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_change(IFileDialogEvents *this, IFileDialog *dialog) {
    IOleWindow *ole = NULL;
    HWND handle = NULL;
    CHECK(IFileDialog_QueryInterface(dialog, &IID_IOleWindow, (void **)&ole) == S_OK);
    CHECK(IOleWindow_GetWindow(ole, &handle) == S_OK && IsWindow(handle));
    IOleWindow_Release(ole);
    strcat(events, ">");
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_selection(IFileDialogEvents *this, IFileDialog *dialog) { return S_OK; }
static HRESULT STDMETHODCALLTYPE ev_share(IFileDialogEvents *this, IFileDialog *a, IShellItem *b, FDE_SHAREVIOLATION_RESPONSE *c) {
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE ev_type(IFileDialogEvents *this, IFileDialog *dialog) {
    UINT type = 0;
    CHECK(IFileDialog_GetFileTypeIndex(dialog, &type) == S_OK);
    sprintf(events + strlen(events), "t%u", type);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_overwrite(IFileDialogEvents *this, IFileDialog *a, IShellItem *b, FDE_OVERWRITE_RESPONSE *answer) {
    strcat(events, "w");
    *answer = overwrite;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ct_query(IFileDialogControlEvents *this, REFIID id, void **result) {
    return ev_query((IFileDialogEvents *)this, id, result);
}
static HRESULT STDMETHODCALLTYPE ct_item(IFileDialogControlEvents *a, IFileDialogCustomize *b, DWORD c, DWORD d) { return S_OK; }
static HRESULT STDMETHODCALLTYPE ct_button(IFileDialogControlEvents *a, IFileDialogCustomize *b, DWORD number) {
    sprintf(events + strlen(events), "b%lu", number);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ct_check(IFileDialogControlEvents *a, IFileDialogCustomize *b, DWORD number, BOOL on) {
    CHECK(b == custom);
    sprintf(events + strlen(events), "c%lu=%d", number, on);
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ct_active(IFileDialogControlEvents *a, IFileDialogCustomize *b, DWORD c) { return S_OK; }
static IFileDialogEventsVtbl ev_table = { ev_query, (void *)ev_hold, (void *)ev_release, ev_ok, ev_changing, ev_change, ev_selection,
    ev_share, ev_type, ev_overwrite };
static IFileDialogControlEventsVtbl ct_table = { ct_query, (void *)ev_hold, (void *)ev_release, ct_item, ct_button, ct_check, ct_active };
static struct { void *table; long count; } listener = { &ev_table, 1 }, controls = { &ct_table, 1 };
static HRESULT STDMETHODCALLTYPE ev_query(IFileDialogEvents *this, REFIID id, void **result) {
    void *found = IsEqualGUID(id, &IID_IFileDialogControlEvents) ? (void *)&controls : (void *)&listener;
    ev_hold(found);
    *result = found;
    return S_OK;
}

static const WCHAR *steps[8];
static int step, answers;
static VOID CALLBACK operate(HWND none, UINT message, UINT_PTR id, DWORD time) {
    HWND dialog = GetActiveWindow();
    const WCHAR *now = steps[step];
    if (!dialog || dialog == window || !now) return;
    step++;
    WCHAR *rest;
    int number = wcstol(now, &rest, 10);
    if (*now == '!') { answers++; PostMessage(dialog, WM_COMMAND, _wtoi(now + 1), 0); }
    else if (*rest == '=') SetDlgItemText(dialog, number, rest + 1);
    else if (*rest == '?') {
        WCHAR text[200];
        GetDlgItemText(dialog, number, text, 200);
        CHECK(!wcscmp(rest + 1, text));
    }
    else if (number >= 100) SendMessage(GetDlgItem(dialog, number), BM_CLICK, 0, 0);
    else if (*rest == '#') {
        SendDlgItemMessage(dialog, number, CB_SETCURSEL, _wtoi(rest + 1), 0);
        SendMessage(dialog, WM_COMMAND, MAKEWPARAM(number, CBN_SELCHANGE), (LPARAM)GetDlgItem(dialog, number));
    } else PostMessage(dialog, WM_COMMAND, number, (LPARAM)GetDlgItem(dialog, number));
}
#define STEPS(...) do { const WCHAR *all[8] = { __VA_ARGS__ }; memcpy(steps, all, sizeof all); step = answers = 0; events[0] = 0; } while (0)
static void touch(const WCHAR *path) {
    HANDLE file = CreateFile(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CHECK(file != INVALID_HANDLE_VALUE);
    CloseHandle(file);
}
static BOOL result_is(const WCHAR *path) {
    IShellItem *item = NULL;
    PWSTR text = NULL;
    CHECK(IFileDialog_GetResult(current, &item) == S_OK && IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &text) == S_OK);
    BOOL same = !wcscmp(text, path);
    CoTaskMemFree(text);
    IShellItem_Release(item);
    return same;
}
static void test_dialog(void) {
    IShellItem *folder = NULL, *parent = NULL, *none = (void *)1;
    SFGAOF flags = 0;
    int order = 5;
    PWSTR text = NULL;
    CreateDirectory(FOLDER, NULL);
    CreateDirectory(FOLDER L"\\Gesperrt", NULL);
    touch(FOLDER L"\\alt.txt");
    CHECK(SHCreateItemFromParsingName(FOLDER L"\\fehlt", NULL, &IID_IShellItem, (void **)&none) == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND) && !none);
    CHECK(SHCreateItemFromParsingName(FOLDER L"\\alt.txt", NULL, &IID_IFileDialog, (void **)&none) == E_NOINTERFACE);
    CHECK(SHCreateItemFromParsingName(FOLDER L"\\alt.txt", NULL, &IID_IShellItem, (void **)&folder) == S_OK);
    CHECK(IShellItem_GetAttributes(folder, SFGAO_FOLDER | SFGAO_FILESYSTEM, &flags) == S_FALSE && flags == SFGAO_FILESYSTEM);
    CHECK(IShellItem_GetParent(folder, &parent) == S_OK);
    CHECK(IShellItem_GetAttributes(parent, SFGAO_FOLDER, &flags) == S_OK && flags == SFGAO_FOLDER);
    CHECK(IShellItem_Compare(folder, parent, 0, &order) == S_FALSE && order > 0);
    CHECK(IShellItem_Compare(folder, folder, 0, &order) == S_OK && order == 0);
    CHECK(IShellItem_GetDisplayName(folder, SIGDN_NORMALDISPLAY, &text) == S_OK && !wcscmp(text, L"alt.txt"));
    CoTaskMemFree(text);
    CHECK(IShellItem_Release(folder) == 0);

    UINT_PTR timer = SetTimer(NULL, 0, 20, operate);
    // Diese Klasse gibt es nirgends.
    static const CLSID unknown = { 0x5d1c7a42, 0x3b0e, 0x4f6d, { 0x9a, 0x11, 0x6e, 0x55, 0x4e, 0x79, 0x75, 0x01 } };
    CHECK(CoCreateInstance(&unknown, NULL, CLSCTX_INPROC_SERVER, &IID_IUnknown, (void **)&none) == REGDB_E_CLASSNOTREG);
    CHECK(CoCreateInstance(&CLSID_FileSaveDialog, NULL, CLSCTX_INPROC_SERVER, &IID_IFileDialog, (void **)&current) == S_OK);
    CHECK(IFileDialog_QueryInterface(current, &IID_IFileOpenDialog, (void **)&none) == E_NOINTERFACE);
    CHECK(IFileDialog_QueryInterface(current, &IID_IFileDialogCustomize, (void **)&custom) == S_OK);
    COMDLG_FILTERSPEC types[] = { { L"Alles", L"*.*" }, { L"Text", L"*.txt" } };
    DWORD cookie = 0, options = 0;
    BOOL on = 5;
    CHECK(IFileDialog_SetFileTypes(current, 2, types) == S_OK && IFileDialog_SetFileTypeIndex(current, 2) == S_OK);
    CHECK(IFileDialog_SetFolder(current, parent) == S_OK && IFileDialog_SetFileName(current, L"alt") == S_OK);
    CHECK(IFileDialog_SetDefaultExtension(current, L"txt") == S_OK);
    CHECK(IFileDialog_GetOptions(current, &options) == S_OK && options & FOS_OVERWRITEPROMPT);
    CHECK(IFileDialog_GetResult(current, &folder) == E_UNEXPECTED && !folder);
    CHECK(IFileDialogCustomize_AddCheckButton(custom, 7, L"&Kästchen", TRUE) == S_OK);
    CHECK(IFileDialogCustomize_AddCheckButton(custom, 7, L"nochmal", TRUE) == E_INVALIDARG);
    CHECK(IFileDialogCustomize_AddPushButton(custom, 8, L"Knopf") == S_OK && IFileDialogCustomize_AddEditBox(custom, 9, L"Feld") == S_OK);
    CHECK(IFileDialogCustomize_AddComboBox(custom, 10) == E_NOTIMPL);
    CHECK(IFileDialog_Advise(current, (IFileDialogEvents *)&listener, &cookie) == S_OK && listener.count == 2);
    // Ersetzen erlaubt OnOverwrite, OnFileOk lehnt den ersten Namen ab und nimmt den zweiten.
    refuse_ok = 1;
    overwrite = FDEOR_ACCEPT;
    STEPS(L"14#0", L"100", L"101", L"102=Neu", L"1", L"13=neu", L"1");
    CHECK(IFileDialog_Show(current, window) == S_OK && result_is(FOLDER L"\\neu.txt"));
    CHECK(!strcmp(events, "t2<>t1c7=0b8woo") && answers == 0);
    CHECK(IFileDialogCustomize_GetCheckButtonState(custom, 7, &on) == S_OK && on == FALSE);
    CHECK(IFileDialogCustomize_GetCheckButtonState(custom, 8, &on) == E_INVALIDARG);
    CHECK(IFileDialogCustomize_GetEditBoxText(custom, 9, &text) == S_OK && !wcscmp(text, L"Neu"));
    CoTaskMemFree(text);
    overwrite = FDEOR_DEFAULT;
    STEPS(L"13=alt.txt", L"1", L"!7", L"13=Gesperrt", L"1", L"10?" FOLDER, L"2");
    CHECK(IFileDialog_Show(current, window) == HRESULT_FROM_WIN32(ERROR_CANCELLED) && answers == 1);
    CHECK(!strcmp(events, "t1<>w<"));
    CHECK(IFileDialog_Unadvise(current, cookie) == S_OK && listener.count == 1 && controls.count == 1);
    CHECK(IFileDialog_Unadvise(current, cookie) == E_INVALIDARG);
    IFileDialogCustomize_Release(custom);
    CHECK(IFileDialog_Release(current) == 0);

    IFileOpenDialog *open = NULL;
    IShellItemArray *all = NULL;
    DWORD count = 0;
    CHECK(CoCreateInstance(&CLSID_FileOpenDialog, NULL, CLSCTX_INPROC_SERVER, &IID_IFileOpenDialog, (void **)&open) == S_OK);
    current = (IFileDialog *)open;
    IFileOpenDialog_SetFolder(open, parent);
    STEPS(L"13=fehlt.txt", L"1", L"!1", L"13=alt.txt", L"1");
    CHECK(IFileOpenDialog_Show(open, window) == S_OK && answers == 1);
    CHECK(IFileOpenDialog_GetResults(open, &all) == S_OK && IShellItemArray_GetCount(all, &count) == S_OK && count == 1);
    CHECK(IShellItemArray_GetItemAt(all, 1, &folder) == E_INVALIDARG && IShellItemArray_GetItemAt(all, 0, &folder) == S_OK);
    IShellItem_Release(folder);
    CHECK(IShellItemArray_Release(all) == 0);
    IFileOpenDialog_SetOptions(open, FOS_PICKFOLDERS | FOS_PATHMUSTEXIST);
    STEPS(L"13=Gesperrt", L"1");
    CHECK(IFileOpenDialog_Show(open, window) == S_OK && result_is(FOLDER L"\\Gesperrt"));
    CHECK(IFileOpenDialog_Release(open) == 0 && IShellItem_Release(parent) == 0);
    KillTimer(NULL, timer);
    DeleteFile(FOLDER L"\\alt.txt");
    CHECK(RemoveDirectory(FOLDER L"\\Gesperrt") && RemoveDirectory(FOLDER));
}

// ---- Fenster ----

static int shows, prints, seen, swallow, tab_draws;
static LRESULT CALLBACK proc(HWND handle, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_SHOWWINDOW) shows += first ? 1 : 100;
    if (message == WM_DRAWITEM && ((DRAWITEMSTRUCT *)second)->CtlType == ODT_TAB) tab_draws++;
    if (message == WM_PRINTCLIENT) {
        prints++;
        FillRect((HDC)first, &(RECT){ 0, 0, 5, 5 }, GetStockObject(BLACK_BRUSH));
        return 0;
    }
    return DefWindowProc(handle, message, first, second);
}
static void settle(void) {
    MSG message;
    while (PeekMessage(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessage(&message);
}
static void test_windows(void) {
    // Mit SetWindowPos gezeigt, muss alles neu gezeichnet werden. WM_SHOWWINDOW schickt nur ShowWindow, so gemessen auf Windows.
    HWND top = CreateWindow(L"Editor", L"Oben", WS_OVERLAPPEDWINDOW, 50, 50, 300, 200, NULL, NULL, NULL, NULL);
    settle();
    shows = 0;
    CHECK(SetWindowPos(top, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW) && shows == 0);
    RECT area, dirty;
    GetClientRect(top, &area);
    CHECK(GetUpdateRect(top, &dirty, FALSE) && EqualRect(&area, &dirty));
    SetWindowPos(top, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_SHOWWINDOW);
    CHECK(shows == 0 && SetWindowPos(top, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_HIDEWINDOW) && shows == 0);
    ShowWindow(top, SW_SHOW);
    CHECK(shows == 1);
    // Viele Kinder übereinander: Der sichtbare Rest darf nicht mit jedem mehr Speicher brauchen.
    HWND last = NULL;
    for (int i = 0; i < 60; i++)
        last = CreateWindow(L"Editor", L"", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, i, i, 100, 60, top, NULL, NULL, NULL);
    HDC dc = GetDC(last);
    CHECK(dc && SetPixel(dc, 99, 59, RGB(1, 2, 3)) != CLR_INVALID && GetPixel(dc, 99, 59) == RGB(1, 2, 3));
    CHECK(GetPixel(dc, 0, 0) == CLR_INVALID || SetPixel(dc, 0, 0, RGB(1, 2, 3)) == CLR_INVALID);
    ReleaseDC(last, dc);
    DestroyWindow(top);
    // Das Eingabefeld ist das erste Kind.
    HWND combo = CreateWindow(L"COMBOBOX", L"", WS_CHILD | CBS_DROPDOWN, 0, 0, 100, 200, window, NULL, NULL, NULL);
    WCHAR name[20];
    CHECK(GetClassName(GetWindow(combo, GW_CHILD), name, 20) && !_wcsicmp(name, L"Edit"));
    SendMessage(combo, CB_LIMITTEXT, 77, 0);
    CHECK(SendMessage(GetWindow(combo, GW_CHILD), EM_GETLIMITTEXT, 0, 0) == 77);
    DestroyWindow(combo);
}
static COLORREF printed(HWND handle, UINT message, LPARAM flags) {
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP bitmap = CreateCompatibleBitmap(screen, 50, 20);
    HGDIOBJ old = SelectObject(dc, bitmap);
    FillRect(dc, &(RECT){ 0, 0, 50, 20 }, GetStockObject(BLACK_BRUSH));
    SendMessage(handle, message, (WPARAM)dc, flags);
    COLORREF color = GetPixel(dc, 45, 3);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    return color;
}
static void test_print(void) {
    HWND own = CreateWindow(L"Editor", L"", WS_CHILD | WS_VISIBLE, 0, 0, 50, 20, window, NULL, NULL, NULL);
    CHECK(printed(own, WM_PRINT, PRF_CLIENT) == RGB(0, 0, 0) && prints == 1);
    CHECK(printed(own, WM_PRINT, PRF_CLIENT | PRF_ERASEBKGND) == GetSysColor(COLOR_WINDOW) && prints == 2);
    HWND edit = CreateWindow(L"EDIT", L"", WS_CHILD | WS_VISIBLE, 0, 0, 50, 20, window, NULL, NULL, NULL);
    CHECK(printed(edit, WM_PRINTCLIENT, PRF_CLIENT) == GetSysColor(COLOR_WINDOW));
    // Reiter, die das Programm selbst zeichnet
    HWND tabs = CreateWindow(WC_TABCONTROL, L"", WS_CHILD | WS_VISIBLE | TCS_OWNERDRAWFIXED, 0, 0, 200, 60, window, NULL, NULL, NULL);
    TCITEM item = { TCIF_TEXT, 0, 0, L"Eins" };
    TabCtrl_InsertItem(tabs, 0, &item);
    TabCtrl_InsertItem(tabs, 1, &item);
    printed(tabs, WM_PRINTCLIENT, PRF_CLIENT);
    CHECK(tab_draws == 2);
    TabCtrl_SetItemSize(tabs, 0, 44); // Darüber bleiben zwei Punkte für den gewählten frei.
    RECT area;
    CHECK(TabCtrl_GetItemRect(tabs, 0, &area) && area.bottom == 46);
    LONG before = area.right - area.left;
    TabCtrl_SetPadding(tabs, 40, 3);
    CHECK(TabCtrl_GetItemRect(tabs, 0, &area) && area.right - area.left > before);
    DestroyWindow(own);
    DestroyWindow(edit);
    DestroyWindow(tabs);
}

// ---- Hooks und Unterklassen ----

static HHOOK first_hook, second_hook;
static LRESULT CALLBACK older(int code, WPARAM first, LPARAM second) {
    seen += 100;
    return CallNextHookEx(NULL, code, first, second);
}
static LRESULT CALLBACK newer(int code, WPARAM first, LPARAM second) {
    CWPSTRUCT *call = (CWPSTRUCT *)second;
    if (call->message == WM_USER + 5 && call->hwnd == window && call->wParam == 6 && call->lParam == 7) seen++;
    return CallNextHookEx(second_hook, code, first, second);
}
static LRESULT CALLBACK keys(int code, WPARAM first, LPARAM second) {
    seen += first == 'K';
    return swallow;
}
static LRESULT CALLBACK sub(HWND handle, UINT message, WPARAM first, LPARAM second, UINT_PTR id, DWORD_PTR data) {
    if (message != WM_USER + 9) return DefSubclassProc(handle, message, first, second);
    return id * 10 + data + DefSubclassProc(handle, message, first, second);
}
static void test_hooks(void) {
    MSG message;
    settle();
    CHECK(!SetWindowsHookEx(WH_KEYBOARD, keys, NULL, 0) && !SetWindowsHookEx(WH_KEYBOARD_LL, keys, NULL, 0));
    first_hook = SetWindowsHookEx(WH_CALLWNDPROC, older, NULL, GetCurrentThreadId());
    second_hook = SetWindowsHookEx(WH_CALLWNDPROC, newer, NULL, GetCurrentThreadId());
    CHECK(first_hook && second_hook);
    seen = 0;
    SendMessage(window, WM_USER + 5, 6, 7);
    CHECK(seen == 101 && UnhookWindowsHookEx(first_hook) && !UnhookWindowsHookEx(first_hook));
    SendMessage(window, WM_USER + 5, 6, 7);
    CHECK(seen == 102 && UnhookWindowsHookEx(second_hook));
    HHOOK key = SetWindowsHookEx(WH_KEYBOARD, keys, NULL, GetCurrentThreadId());
    seen = 0;
    PostMessage(window, WM_KEYDOWN, 'K', 1);
    CHECK(PeekMessage(&message, window, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE) && seen == 1);
    swallow = 1;
    PostMessage(window, WM_KEYDOWN, 'K', 1);
    CHECK(!PeekMessage(&message, window, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE) && seen == 2);
    UnhookWindowsHookEx(key);

    DWORD_PTR data = 0;
    CHECK(SetWindowSubclass(window, sub, 1, 1) && SetWindowSubclass(window, sub, 2, 2) && SetWindowSubclass(window, sub, 1, 3));
    CHECK(SendMessage(window, WM_USER + 9, 0, 0) == 13 + 22 && GetWindowSubclass(window, sub, 1, &data) && data == 3);
    CHECK(RemoveWindowSubclass(window, sub, 1) && !RemoveWindowSubclass(window, sub, 1));
    CHECK(SendMessage(window, WM_USER + 9, 0, 0) == 22 && RemoveWindowSubclass(window, sub, 2));
    CHECK(SendMessage(window, WM_USER + 9, 0, 0) == 0);
}
static void test_controls(void) {
    HWND tips = CreateWindow(TOOLTIPS_CLASS, NULL, WS_POPUP | TTS_ALWAYSTIP, 0, 0, 0, 0, window, NULL, NULL, NULL);
    WCHAR text[80] = L"";
    TOOLINFO tool = { sizeof tool, 0, window, 5, { 0, 0, 10, 10 }, NULL, L"Hinweis" };
    CHECK(tips && SendMessage(tips, TTM_ADDTOOL, 0, (LPARAM)&tool) && SendMessage(tips, TTM_GETTOOLCOUNT, 0, 0) == 1);
    tool.lpszText = text;
    SendMessage(tips, TTM_GETTEXT, 80, (LPARAM)&tool);
    CHECK(!wcscmp(text, L"Hinweis"));
    tool.lpszText = L"Neu";
    SendMessage(tips, TTM_UPDATETIPTEXT, 0, (LPARAM)&tool);
    tool.lpszText = text;
    SendMessage(tips, TTM_GETTEXT, 80, (LPARAM)&tool);
    CHECK(!wcscmp(text, L"Neu"));
    SendMessage(tips, TTM_DELTOOL, 0, (LPARAM)&tool);
    CHECK(SendMessage(tips, TTM_GETTOOLCOUNT, 0, 0) == 0 && DestroyWindow(tips));

    HWND slider = CreateWindow(TRACKBAR_CLASS, NULL, WS_CHILD | WS_VISIBLE, 0, 0, 200, 30, window, NULL, NULL, NULL);
    SendMessage(slider, TBM_SETRANGE, TRUE, MAKELONG(20, 200));
    SendMessage(slider, TBM_SETPOS, TRUE, 500);
    CHECK(SendMessage(slider, TBM_GETPOS, 0, 0) == 200 && SendMessage(slider, TBM_GETRANGEMIN, 0, 0) == 20);
    SendMessage(slider, WM_KEYDOWN, VK_HOME, 0);
    CHECK(SendMessage(slider, TBM_GETPOS, 0, 0) == 20);
    SendMessage(slider, WM_KEYDOWN, VK_RIGHT, 0);
    CHECK(SendMessage(slider, TBM_GETPOS, 0, 0) == 21 && DestroyWindow(slider));
}

// ---- Dateien, Threads, Pfade ----

static LONG worked;
static VOID CALLBACK work(PTP_CALLBACK_INSTANCE instance, PVOID context, PTP_WORK self) { InterlockedAdd(&worked, *(int *)context); }
static DWORD WINAPI pusher(void *list) {
    for (int i = 0; i < 500; i++) {
        SLIST_ENTRY *entry = InterlockedPopEntrySList(list);
        if (entry) InterlockedPushEntrySList(list, entry);
    }
    return 0;
}
static void test_system(void) {
    const WCHAR *ini = L"C:\\Benutzer\\Nutzer\\Editor.ini";
    WCHAR text[100];
    CHECK(WritePrivateProfileString(L"Eins", L"Zahl", L"42", ini) && WritePrivateProfileString(L"Eins", L"Text", L"\" mit Rand \"", ini));
    CHECK(WritePrivateProfileString(L"Zwei", L"a", L"b", ini) && GetPrivateProfileInt(L"eins", L"ZAHL", 7, ini) == 42);
    CHECK(GetPrivateProfileString(L"Eins", L"Text", L"", text, 100, ini) == 10 && !wcscmp(text, L" mit Rand "));
    CHECK(GetPrivateProfileString(L"Eins", L"Fehlt", L"sonst", text, 4, ini) == 3 && !wcscmp(text, L"son"));
    CHECK(GetPrivateProfileSectionNames(text, 100, ini) == 10 && !memcmp(text, L"Eins\0Zwei\0", 22));
    CHECK(WritePrivateProfileString(L"Eins", L"Zahl", NULL, ini) && GetPrivateProfileInt(L"Eins", L"Zahl", 7, ini) == 7);
    CHECK(WritePrivateProfileString(L"Eins", NULL, NULL, ini) && GetPrivateProfileSectionNames(text, 100, ini) == 5);
    DeleteFile(ini);

    int three = 3;
    PTP_WORK job = CreateThreadpoolWork(work, &three, NULL);
    for (int i = 0; i < 20; i++) SubmitThreadpoolWork(job);
    WaitForThreadpoolWorkCallbacks(job, FALSE);
    CHECK(worked == 60);
    CloseThreadpoolWork(job);

    static SLIST_HEADER list;
    static SLIST_ENTRY entries[8];
    InitializeSListHead(&list);
    for (int i = 0; i < 8; i++) InterlockedPushEntrySList(&list, &entries[i]);
    CHECK(QueryDepthSList(&list) == 8);
    HANDLE threads[3];
    for (int i = 0; i < 3; i++) threads[i] = CreateThread(NULL, 0, pusher, &list, 0, NULL);
    CHECK(WaitForMultipleObjects(3, threads, TRUE, 10000) == 0);
    int count = 0;
    for (SLIST_ENTRY *entry = InterlockedFlushSList(&list); entry; entry = entry->Next) count++;
    CHECK(count == 8 && !InterlockedPopEntrySList(&list));

    // Ein Programm nur zum Ansehen: aufgeteilt wie beim Laden, aber nicht beschreib- oder ausführbar
    HANDLE file = CreateFile(L"C:\\Windows\\System32\\shlwapi.dll", GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE map = CreateFileMapping(file, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
    BYTE *view = map ? MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0) : NULL;
    MEMORY_BASIC_INFORMATION memory;
    CHECK(view && view[0] == 'M' && VirtualQuery(view + 0x1000, &memory, sizeof memory) && memory.Protect == PAGE_READONLY);
    IMAGE_NT_HEADERS *head = (void *)(view + ((IMAGE_DOS_HEADER *)view)->e_lfanew);
    IMAGE_EXPORT_DIRECTORY *names = (void *)(view + head->OptionalHeader.DataDirectory[0].VirtualAddress);
    CHECK(!_stricmp((char *)view + names->Name, "shlwapi.dll"));
    CHECK(UnmapViewOfFile(view) && CloseHandle(map) && CloseHandle(file));

    CHECK(PathCombine(text, L"C:\\a\\b", L"..\\c.txt") && !wcscmp(text, L"C:\\a\\c.txt"));
    CHECK(!wcscmp(PathFindFileName(text), L"c.txt") && !wcscmp(PathFindExtension(text), L".txt"));
    PathRemoveExtension(text);
    CHECK(!wcscmp(text, L"C:\\a\\c") && PathRemoveFileSpec(text) && !wcscmp(text, L"C:\\a"));
    CHECK(PathIsRelative(L"a\\b") && !PathIsRelative(L"C:\\a") && !PathIsRelative(L"\\a"));
    CHECK(PathMatchSpec(L"Datei.TXT", L"*.md;*.txt") && !PathMatchSpec(L"Datei.txt", L"*.md"));
    CHECK(PathFileExists(L"C:\\Windows") && PathIsDirectory(L"C:\\Windows") && !PathFileExists(L"C:\\Fehlt"));
    DWORD ignored;
    CHECK(GetFileVersionInfoSize(L"C:\\Fehlt.exe", &ignored) == 0);
}

int main(void) {
    WNDCLASS class = { 0, proc, 0, 0, GetModuleHandle(NULL), 0, LoadCursor(NULL, IDC_ARROW), (HBRUSH)6, NULL, L"Editor" };
    CHECK(RegisterClass(&class) && CoInitialize(NULL) == S_OK);
    window = CreateWindow(L"Editor", L"Editor", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, NULL, NULL, NULL, NULL);
    InitCommonControls();
    test_system();
    test_windows();
    test_print();
    test_hooks();
    test_controls();
    test_dialog();
    printf("Editor geprüft\n");
    fflush(stdout);
    ExitProcess(0);
}
