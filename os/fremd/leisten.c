// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft Liste, Leisten, Karteireiter und Eigenschaftsseiten aus comctl32 und das Bewegen von Dateien mit
// shell32, so wie es Dateimanager benutzen. Übersetzt wie steuerung.c.
#define UNICODE
#include <windows.h>
#include <commctrl.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#define CHECK(x) do { if (!(x)) { printf("%d: %s\n", __LINE__, #x); fflush(stdout); ExitProcess(1); } } while (0)

static HWND window, list;
static int changes, asked, deleted, dropped, commands, veto, steps, heights, renamed, menus;

static LRESULT CALLBACK proc(HWND handle, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_COMMAND) commands = commands * 100 + LOWORD(first);
    if (message == WM_SYSCOMMAND && first == SC_KEYMENU) return menus++;
    if (message != WM_NOTIFY) return DefWindowProcW(handle, message, first, second);
    NMHDR *head = (NMHDR *)second;
    NMLISTVIEW *item = (NMLISTVIEW *)second;
    switch ((int)head->code) {
    case (int)LVN_ITEMCHANGING: return veto;
    case (int)LVN_ITEMCHANGED: changes++; break;
    case (int)LVN_DELETEITEM: deleted += (int)item->lParam; break;
    case (int)LVN_GETDISPINFOW: {
        LVITEMW *wanted = &((NMLVDISPINFOW *)second)->item;
        asked++;
        if (wanted->mask & LVIF_TEXT) swprintf(wanted->pszText, wanted->cchTextMax, L"%d/%d", (int)wanted->lParam, wanted->iSubItem);
        break;
    }
    case (int)LVN_ENDLABELEDITW: renamed += ((NMLVDISPINFOW *)second)->item.pszText != NULL; return TRUE;
    case (int)TBN_DROPDOWN: dropped = ((NMTOOLBARW *)second)->iItem; break;
    case (int)UDN_DELTAPOS: steps += ((NMUPDOWN *)second)->iDelta; break;
    case (int)RBN_HEIGHTCHANGE: heights++; break;
    }
    return 0;
}
static HWND child(const WCHAR *class, DWORD style, int width, int height, int number) {
    HWND made = CreateWindowW(class, L"", WS_CHILD | WS_VISIBLE | style, 0, 0, width, height, window, (HMENU)(ULONG_PTR)number, NULL, NULL);
    CHECK(made);
    return made;
}
#define ASK(handle, message, first, second) SendMessageW(handle, message, (WPARAM)(first), (LPARAM)(second))
static void click(HWND handle, int x, int y, WPARAM keys) {
    ASK(handle, WM_LBUTTONDOWN, MK_LBUTTON | keys, MAKELPARAM(x, y));
    ASK(handle, WM_LBUTTONUP, keys, MAKELPARAM(x, y));
}

// ---- Liste ----

static int add(int at, WCHAR *text, int data) {
    LVITEMW item = { LVIF_TEXT | LVIF_PARAM, at };
    item.pszText = text;
    item.lParam = data;
    return (int)ASK(list, LVM_INSERTITEMW, 0, &item);
}
static const WCHAR *cell(int row, int column) {
    static WCHAR text[40];
    LVITEMW item = { 0 };
    item.iSubItem = column;
    item.pszText = text;
    item.cchTextMax = 40;
    text[0] = 0;
    ASK(list, LVM_GETITEMTEXTW, row, &item);
    return text;
}
static int CALLBACK reverse(LPARAM a, LPARAM b, LPARAM sign) {
    return (int)((a - b) * sign);
}
#define STATE(row) ((int)ASK(list, LVM_GETITEMSTATE, row, LVIS_SELECTED | LVIS_FOCUSED))
#define NEXT(row, how) ((int)ASK(list, LVM_GETNEXTITEM, row, how))

static void test_list(void) {
    list = child(WC_LISTVIEWW, LVS_REPORT | LVS_EDITLABELS | LVS_SHOWSELALWAYS, 300, 200, 5);
    LVCOLUMNW column = { LVCF_TEXT | LVCF_WIDTH | LVCF_FMT, LVCFMT_LEFT, 120, L"Name" };
    CHECK(ASK(list, LVM_INSERTCOLUMNW, 0, &column) == 0);
    column.pszText = L"Größe";
    column.fmt = LVCFMT_RIGHT;
    column.cx = 60;
    CHECK(ASK(list, LVM_INSERTCOLUMNW, 1, &column) == 1 && ASK(list, LVM_GETCOLUMNWIDTH, 1, 0) == 60);
    CHECK(add(0, L"b", 2) == 0 && add(0, L"a", 1) == 0 && add(99, LPSTR_TEXTCALLBACKW, 4) == 2);
    CHECK(ASK(list, LVM_GETITEMCOUNT, 0, 0) == 3 && !wcscmp(cell(1, 0), L"b"));
    // Was nie gesetzt wurde, muss das Programm sagen.
    asked = 0;
    CHECK(!wcscmp(cell(2, 0), L"4/0") && !wcscmp(cell(0, 1), L"1/1") && asked == 2);
    LVITEMW set = { LVIF_TEXT, 0, 1 };
    set.pszText = L"17";
    CHECK(ASK(list, LVM_SETITEMTEXTW, 0, &set) && !wcscmp(cell(0, 1), L"17") && asked == 2);
    // Zu kurzer Platz: abgeschnitten, aber mit 0
    WCHAR tight[3] = L"xy";
    set.pszText = tight;
    set.cchTextMax = 2;
    CHECK(ASK(list, LVM_GETITEMTEXTW, 0, &set) == 1 && !wcscmp(tight, L"1"));
    CHECK(ASK(list, LVM_SORTITEMS, -1, reverse) && !wcscmp(cell(2, 0), L"a") && !wcscmp(cell(2, 1), L"17"));
    ASK(list, LVM_SORTITEMS, 1, reverse);

    // Klick, Klick mit Strg und mit Umschalt
    RECT place = { LVIR_BOUNDS };
    CHECK(ASK(list, LVM_GETITEMRECT, 1, &place) && place.bottom > place.top && !ASK(list, LVM_GETITEMRECT, 3, &place));
    int height = place.bottom - place.top, top = place.top + height / 2;
    LVHITTESTINFO hit = { { 130, top } };
    CHECK(ASK(list, LVM_SUBITEMHITTEST, 0, &hit) == 1 && hit.iSubItem == 1 && hit.flags & LVHT_ONITEM);
    changes = 0;
    click(list, 30, top - height, 0);
    CHECK(STATE(0) == 3 && changes == 2 && ASK(list, LVM_GETSELECTEDCOUNT, 0, 0) == 1);
    click(list, 30, top + height, MK_CONTROL);
    CHECK(STATE(0) == LVIS_SELECTED && STATE(1) == 0 && STATE(2) == 3 && NEXT(-1, LVNI_SELECTED) == 0 && NEXT(0, LVNI_SELECTED) == 2);
    click(list, 30, top, MK_SHIFT);
    CHECK(ASK(list, LVM_GETSELECTEDCOUNT, 0, 0) == 2 && STATE(0) == 0 && NEXT(-1, LVNI_FOCUSED) == 1 && NEXT(2, LVNI_ALL) == -1);
    veto = 1;
    ASK(list, WM_KEYDOWN, VK_HOME, 0);
    CHECK(STATE(0) == 0);
    veto = 0;
    ASK(list, WM_KEYDOWN, VK_HOME, 0);
    CHECK(STATE(0) == 3 && ASK(list, LVM_GETSELECTEDCOUNT, 0, 0) == 1);
    // Zeile -1 meint beim Zustand alle, sonst gibt es sie nicht.
    LVITEMW all = { 0 };
    all.stateMask = all.state = LVIS_SELECTED;
    CHECK(ASK(list, LVM_SETITEMSTATE, -1, &all) && ASK(list, LVM_GETSELECTEDCOUNT, 0, 0) == 3);
    ASK(list, LVM_ENSUREVISIBLE, -1, 0);
    CHECK(!ASK(list, LVM_DELETEITEM, -1, 0) && !ASK(list, LVM_GETITEMSTATE, -1, 3) && !ASK(list, LVM_GETITEMRECT, -1, &place));

    // Umbenennen. GWLP_USERDATA des Felds gehört dem Programm.
    HWND edit = (HWND)ASK(list, LVM_EDITLABELW, 1, 0);
    CHECK(edit && (HWND)ASK(list, LVM_GETEDITCONTROL, 0, 0) == edit && !SetWindowLongPtrW(edit, GWLP_USERDATA, 77));
    SetWindowTextW(edit, L"neu");
    ASK(edit, WM_KEYDOWN, VK_RETURN, 0);
    CHECK(renamed == 1 && !IsWindow(edit) && !wcscmp(cell(1, 0), L"neu"));
    edit = (HWND)ASK(list, LVM_EDITLABELW, 1, 0);
    SetWindowTextW(edit, L"doch nicht");
    ASK(edit, WM_KEYDOWN, VK_ESCAPE, 0);
    CHECK(renamed == 1 && !wcscmp(cell(1, 0), L"neu"));

    int order[2] = { 1, 0 }, wrong[2] = { 1, 1 };
    CHECK(ASK(list, LVM_SETCOLUMNORDERARRAY, 2, order) && !ASK(list, LVM_SETCOLUMNORDERARRAY, 2, wrong));
    CHECK(ASK(list, LVM_DELETECOLUMN, 0, 0) && !ASK(list, LVM_DELETECOLUMN, 1, 0));
    deleted = 0;
    CHECK(ASK(list, LVM_DELETEITEM, 0, 0) && deleted == 1 && ASK(list, LVM_DELETEALLITEMS, 0, 0) && deleted == 7);
    UpdateWindow(list);
    DestroyWindow(list);

    // Nur die Anzahl steht in der Liste.
    list = child(WC_LISTVIEWW, LVS_REPORT | LVS_OWNERDATA, 300, 200, 5);
    ASK(list, LVM_INSERTCOLUMNW, 0, &column);
    ASK(list, LVM_SETITEMCOUNT, 100000, 0);
    ASK(list, LVM_ENSUREVISIBLE, 99999, 0);
    CHECK(ASK(list, LVM_GETITEMCOUNT, 0, 0) == 100000 && ASK(list, LVM_GETTOPINDEX, 0, 0) > 99900 && !wcscmp(cell(5, 0), L"0/0"));
    UpdateWindow(list);
    DestroyWindow(list);
}

// ---- Bilder, Leisten, kleine Steuerelemente ----

static void test_bars(void) {
    HIMAGELIST images = ImageList_Create(16, 16, ILC_COLOR32 | ILC_MASK, 1, 1);
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP strip = CreateBitmap(48, 16, 1, 32, NULL), target = CreateBitmap(16, 16, 1, 32, NULL);
    SelectObject(dc, strip);
    RECT part = { 0, 0, 48, 16 };
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    FillRect(dc, &part, red);
    SetPixel(dc, 16, 0, RGB(255, 0, 255));
    SelectObject(dc, target);
    CHECK(ImageList_AddMasked(images, strip, RGB(255, 0, 255)) == 0 && ImageList_GetImageCount(images) == 3);
    PatBlt(dc, 0, 0, 16, 16, WHITENESS);
    CHECK(ImageList_Draw(images, 1, dc, 0, 0, ILD_TRANSPARENT) && !ImageList_Draw(images, 3, dc, 0, 0, 0));
    CHECK(GetPixel(dc, 0, 0) == RGB(255, 255, 255) && GetPixel(dc, 1, 0) == RGB(255, 0, 0));
    HICON icon = ImageList_GetIcon(images, 1, 0);
    CHECK(icon && ImageList_ReplaceIcon(images, -1, icon) == 3 && ImageList_ReplaceIcon(images, 9, icon) == -1);
    PatBlt(dc, 0, 0, 16, 16, WHITENESS);
    ImageList_Draw(images, 3, dc, 0, 0, 0);
    CHECK(GetPixel(dc, 0, 0) == RGB(255, 255, 255) && GetPixel(dc, 1, 0) == RGB(255, 0, 0));

    HWND bar = child(TOOLBARCLASSNAMEW, TBSTYLE_FLAT, 0, 0, 6);
    ASK(bar, TB_BUTTONSTRUCTSIZE, sizeof(TBBUTTON), 0);
    ASK(bar, TB_SETIMAGELIST, 0, images);
    TBBUTTON buttons[5] = { { 0, 11, TBSTATE_ENABLED, BTNS_BUTTON }, { 0, 0, 0, BTNS_SEP }, { 1, 12, TBSTATE_ENABLED, BTNS_CHECKGROUP },
        { 2, 13, TBSTATE_ENABLED, BTNS_CHECKGROUP }, { 1, 14, TBSTATE_ENABLED, BTNS_DROPDOWN } };
    buttons[0].iString = (INT_PTR)L"Hinzufügen";
    CHECK(ASK(bar, TB_ADDBUTTONSW, 5, buttons) && ASK(bar, TB_BUTTONCOUNT, 0, 0) == 5 && ASK(bar, TB_COMMANDTOINDEX, 14, 0) == 4);
    ASK(bar, TB_AUTOSIZE, 0, 0);
    RECT all, own, place[5];
    GetClientRect(window, &all);
    GetClientRect(bar, &own);
    for (int i = 0; i < 5; i++) CHECK(ASK(bar, TB_GETITEMRECT, i, &place[i]) && (!i || place[i].left == place[i - 1].right));
    CHECK(own.right == all.right && own.bottom >= place[0].bottom && place[0].bottom > 16);
    WCHAR text[20];
    CHECK(ASK(bar, TB_GETBUTTONTEXTW, 11, text) == 10 && !wcscmp(text, L"Hinzufügen"));
    commands = 0;
    click(bar, place[0].left + 5, 10, 0);
    ASK(bar, TB_ENABLEBUTTON, 11, FALSE);
    click(bar, place[0].left + 5, 10, 0);
    CHECK(commands == 11 && !ASK(bar, TB_ISBUTTONENABLED, 11, 0));
    click(bar, place[2].left + 5, 10, 0);
    click(bar, place[3].left + 5, 10, 0);
    CHECK(commands == 111213 && !ASK(bar, TB_ISBUTTONCHECKED, 12, 0) && ASK(bar, TB_ISBUTTONCHECKED, 13, 0));
    click(bar, place[4].right - 4, 10, 0);
    CHECK(dropped == 14 && commands == 111213);
    // Loslassen neben dem Knopf ist kein Klick.
    ASK(bar, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(place[2].left + 5, 10));
    ASK(bar, WM_LBUTTONUP, 0, MAKELPARAM(place[3].left + 5, 10));
    CHECK(commands == 111213 && ASK(bar, TB_HIDEBUTTON, 11, TRUE) && ASK(bar, TB_GETITEMRECT, 1, &own) && own.left < place[1].left);
    CHECK(ASK(bar, TB_DELETEBUTTON, 0, 0) && !ASK(bar, TB_DELETEBUTTON, 4, 0) && ASK(bar, TB_GETSTATE, 11, 0) == -1);

    // Sammelleiste: zwei Leisten in einer Zeile, auch mit Rahmen bleibt die Breite
    DWORD version[5] = { sizeof version };
    CHECK(!((HRESULT (WINAPI *)(DWORD *))GetProcAddress(GetModuleHandleW(L"comctl32"), "DllGetVersion"))(version) && version[1] == 5);
    HWND rebar = child(REBARCLASSNAMEW, WS_BORDER | CCS_NOPARENTALIGN, 320, 0, 8), field = child(WC_EDITW, 0, 10, 10, 9);
    REBARBANDINFOW band = { sizeof band, RBBIM_CHILD | RBBIM_CHILDSIZE | RBBIM_SIZE | RBBIM_ID };
    band.hwndChild = bar;
    band.cxMinChild = 100;
    band.cyMinChild = 30;
    band.cx = 100;
    band.wID = 3;
    CHECK(ASK(rebar, RB_INSERTBANDW, -1, &band));
    band.hwndChild = field;
    band.cyMinChild = 24;
    band.wID = 4;
    CHECK(ASK(rebar, RB_INSERTBANDW, -1, &band) && ASK(rebar, RB_GETROWCOUNT, 0, 0) == 1 && ASK(rebar, RB_IDTOINDEX, 4, 0) == 1);
    GetWindowRect(rebar, &own);
    CHECK(own.right - own.left == 320 && own.bottom - own.top == ASK(rebar, RB_GETBARHEIGHT, 0, 0) + 2 && heights > 0);
    CHECK(GetParent(field) == rebar && GetParent(bar) == rebar);
    band.fMask = RBBIM_STYLE;
    band.fStyle = RBBS_BREAK;
    CHECK(ASK(rebar, RB_SETBANDINFOW, 1, &band) && ASK(rebar, RB_GETROWCOUNT, 0, 0) == 2);
    UpdateWindow(rebar);
    DestroyWindow(rebar);

    HWND status = CreateStatusWindowW(WS_CHILD | WS_VISIBLE, L"bereit", window, 10);
    int edges[3] = { 50, 100, -1 };
    CHECK(status && ASK(status, SB_SETPARTS, 3, edges) && ASK(status, SB_SETTEXTW, 2, L"drei") && !ASK(status, SB_SETTEXTW, 3, L"x"));
    CHECK(LOWORD(ASK(status, SB_GETTEXTW, 2, text)) == 4 && !wcscmp(text, L"drei") && LOWORD(ASK(status, SB_GETTEXTLENGTHW, 0, 0)) == 6);
    GetClientRect(status, &own);
    CHECK(ASK(status, SB_GETRECT, 2, &part) && part.left == 100 && part.right == own.right && own.right == all.right);
    UpdateWindow(status);
    DestroyWindow(status);

    HWND progress = child(PROGRESS_CLASSW, 0, 100, 20, 11);
    ASK(progress, PBM_SETRANGE32, 0, 1000000);
    CHECK(ASK(progress, PBM_SETPOS, 2000000, 0) == 0 && ASK(progress, PBM_GETPOS, 0, 0) == 1000000);
    ASK(progress, PBM_SETSTEP, 5, 0);
    ASK(progress, PBM_STEPIT, 0, 0);
    CHECK(ASK(progress, PBM_GETPOS, 0, 0) == 0);
    UpdateWindow(progress);

    HWND number = child(WC_EDITW, 0, 80, 24, 12);
    HWND spin = child(UPDOWN_CLASSW, UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_AUTOBUDDY, 0, 0, 13);
    CHECK((HWND)ASK(spin, UDM_GETBUDDY, 0, 0) == number);
    ASK(spin, UDM_SETRANGE32, 0, 5000);
    ASK(spin, UDM_SETPOS32, 0, 1234);
    CHECK(GetWindowTextW(number, text, 20) == 5 && !wcscmp(text, L"1.234"));
    SetWindowTextW(number, L"4999");
    GetClientRect(spin, &own);
    for (int i = 0; i < 3; i++) click(spin, 5, 2, 0);
    BOOL bad = TRUE;
    CHECK(steps == 3 && ASK(spin, UDM_GETPOS32, 0, &bad) == 5000 && !bad);
    click(spin, 5, own.bottom - 2, 0);
    CHECK(ASK(spin, UDM_GETPOS32, 0, 0) == 4999);
    SetWindowTextW(number, L"viel");
    ASK(spin, UDM_GETPOS32, 0, &bad);
    CHECK(bad);

    HWND combo = child(WC_COMBOBOXEXW, WS_BORDER | CBS_DROPDOWN, 200, 200, 14);
    ASK(combo, CBEM_SETIMAGELIST, 0, images);
    COMBOBOXEXITEMW entry = { CBEIF_TEXT | CBEIF_LPARAM | CBEIF_IMAGE, -1, L"zwei" };
    entry.lParam = 22;
    CHECK(ASK(combo, CBEM_INSERTITEMW, 0, &entry) == 0);
    entry.iItem = 0;
    entry.pszText = L"eins";
    entry.lParam = 11;
    CHECK(ASK(combo, CBEM_INSERTITEMW, 0, &entry) == 0 && ASK(combo, CB_GETCOUNT, 0, 0) == 2);
    ASK(combo, CB_SETCURSEL, 1, 0);
    CHECK(ASK(combo, CB_GETITEMDATA, 0, 0) == 11 && GetWindowTextW(combo, text, 20) == 4 && !wcscmp(text, L"zwei"));
    HWND edit = (HWND)ASK(combo, CBEM_GETEDITCONTROL, 0, 0);
    GetWindowRect(combo, &own);
    CHECK(edit && !SetWindowLongPtrW(edit, GWLP_USERDATA, 5) && own.right - own.left == 200 && own.bottom - own.top < 60);
    ASK(edit, WM_KEYDOWN, VK_RETURN, 0);
    CHECK(ASK(combo, CB_DELETESTRING, 0, 0) == 1 && ASK(combo, CB_GETITEMDATA, 0, 0) == 22);
    UpdateWindow(combo);
    CHECK(ImageList_Destroy(images) && !ImageList_Destroy(images));
    UpdateWindow(combo);
    DestroyWindow(combo);
    DeleteDC(dc);
}

// ---- Eigenschaftsseiten ----

static char said[100];
static int refuse;
static INT_PTR CALLBACK page(HWND dialog, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_INITDIALOG) SetWindowLongPtrW(dialog, GWLP_USERDATA, ((PROPSHEETPAGEW *)second)->lParam);
    if (message != WM_NOTIFY) return FALSE;
    int number = (int)GetWindowLongPtrW(dialog, GWLP_USERDATA), code = (int)((NMHDR *)second)->code, answer = 0;
    CHECK(((NMHDR *)second)->hwndFrom == GetParent(dialog));
    const char *name = code == (int)PSN_SETACTIVE ? "+" : code == (int)PSN_KILLACTIVE ? "-" : code == (int)PSN_APPLY ? "!" : code == (int)PSN_RESET ? "x" : NULL;
    if (name) sprintf(said + strlen(said), "%s%d", name, number);
    if (code == (int)PSN_KILLACTIVE) answer = refuse;
    SetWindowLongPtrW(dialog, DWLP_MSGRESULT, answer);
    return TRUE;
}
static int cancel;
static VOID CALLBACK drive(HWND none, UINT message, UINT_PTR id, DWORD time) {
    HWND sheet = GetActiveWindow(), tabs = (HWND)ASK(sheet, PSM_GETTABCONTROL, 0, 0);
    if (!tabs) return;
    KillTimer(NULL, id);
    WCHAR text[20] = L"";
    TCITEMW item = { TCIF_TEXT, 0, 0, text, 20 };
    CHECK(ASK(tabs, TCM_GETITEMCOUNT, 0, 0) == 2 && ASK(tabs, TCM_GETITEMW, 1, &item) && !wcscmp(text, L"Zweite"));
    HWND one = (HWND)ASK(sheet, PSM_GETCURRENTPAGEHWND, 0, 0), apply = GetDlgItem(sheet, 0x3021);
    RECT place;
    ASK(tabs, TCM_GETITEMRECT, 1, &place);
    refuse = 1;
    click(tabs, place.left + 5, 5, 0);
    CHECK((HWND)ASK(sheet, PSM_GETCURRENTPAGEHWND, 0, 0) == one && ASK(tabs, TCM_GETCURSEL, 0, 0) == 0);
    refuse = 0;
    click(tabs, place.left + 5, 5, 0);
    HWND two = (HWND)ASK(sheet, PSM_GETCURRENTPAGEHWND, 0, 0);
    CHECK(two != one && IsWindowVisible(two) && !IsWindowVisible(one) && !IsWindowEnabled(apply));
    ASK(sheet, PSM_CHANGED, two, 0);
    CHECK(IsWindowEnabled(apply));
    ASK(sheet, WM_COMMAND, cancel ? IDCANCEL : IDOK, 0);
}
static void test_sheet(void) {
    // Zwei leere Seiten: Stil, erweiterter Stil, Anzahl, Lage, dann kein Menü, keine Klasse, kein Titel
    static WORD template[2][512] = { { 0, 0x4000, 0, 0, 0, 0, 0, 150, 80 }, { 0, 0x4000, 0, 0, 0, 0, 0, 180, 60 } };
    PROPSHEETPAGEW pages[2] = { { sizeof *pages, PSP_DLGINDIRECT | PSP_USETITLE } };
    pages[0].pResource = (LPCDLGTEMPLATEW)template[0];
    pages[0].pszTitle = L"Erste";
    pages[0].pfnDlgProc = page;
    pages[0].lParam = 1;
    pages[1] = pages[0];
    pages[1].pResource = (LPCDLGTEMPLATEW)template[1];
    pages[1].pszTitle = L"Zweite";
    pages[1].lParam = 2;
    PROPSHEETHEADERW head = { sizeof head, PSH_PROPSHEETPAGE, window };
    head.pszCaption = L"Einstellungen";
    head.nPages = 2;
    head.ppsp = pages;
    SetTimer(NULL, 0, 10, drive);
    CHECK(PropertySheetW(&head) == 1 && !strcmp(said, "+1-1-1+2-2!1!2"));
    said[0] = 0;
    cancel = 1;
    SetTimer(NULL, 0, 10, drive);
    CHECK(PropertySheetW(&head) == 0 && !strcmp(said, "+1-1-1+2x1x2") && IsWindowEnabled(window));
}

// ---- Dateien ----

#define HOME L"C:\\Benutzer\\Nutzer\\Dokumente\\leisten"
static void touch(const WCHAR *path, char content) {
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD done;
    CHECK(file != INVALID_HANDLE_VALUE && WriteFile(file, &content, 1, &done, NULL));
    CloseHandle(file);
}
static char content(const WCHAR *path) {
    HANDLE file = CreateFileW(path, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    DWORD done;
    char found = 0;
    if (file == INVALID_HANDLE_VALUE) return 0;
    ReadFile(file, &found, 1, &done, NULL);
    CloseHandle(file);
    return found;
}
static int operate(UINT work, const WCHAR *from, const WCHAR *to, FILEOP_FLAGS flags) {
    SHFILEOPSTRUCTW order = { NULL, work, from, to, (FILEOP_FLAGS)(flags | FOF_NOERRORUI | FOF_NOCONFIRMATION) };
    int result = SHFileOperationW(&order);
    CHECK(!order.fAnyOperationsAborted);
    return result;
}
#define THERE(path) (GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES)
static void test_files(void) {
    CreateDirectoryW(HOME, NULL);
    CreateDirectoryW(HOME L"\\a", NULL);
    CreateDirectoryW(HOME L"\\a\\tief", NULL);
    touch(HOME L"\\a\\eins.txt", '1');
    touch(HOME L"\\a\\tief\\zwei.txt", '2');
    // In jedem Ordner stehen auch `.` und `..`, ganz oben nicht.
    WIN32_FIND_DATAW found;
    HANDLE search = FindFirstFileW(HOME L"\\*", &found);
    CHECK(search != INVALID_HANDLE_VALUE && !wcscmp(found.cFileName, L".") && FindNextFileW(search, &found) && !wcscmp(found.cFileName, L".."));
    CHECK(found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY && FindNextFileW(search, &found) && !wcscmp(found.cFileName, L"a"));
    FindClose(search);
    search = FindFirstFileW(L"C:\\*", &found);
    CHECK(found.cFileName[0] != '.');
    FindClose(search);

    CHECK(!operate(FO_COPY, HOME L"\\a\0", HOME L"\\b\0", 0) && content(HOME L"\\b\\tief\\zwei.txt") == '2');
    CHECK(!operate(FO_COPY, HOME L"\\a\\*.txt\0", HOME L"\\b\0", FOF_RENAMEONCOLLISION) && content(HOME L"\\b\\eins (2).txt") == '1');
    // In sich selbst und auf sich selbst geht nicht, und nichts geht dabei verloren.
    CHECK(operate(FO_COPY, HOME L"\\a\0", HOME L"\\a\\tief\0", 0) && operate(FO_MOVE, HOME L"\\a\0", HOME L"\\A\\tief\\x\0", FOF_MULTIDESTFILES));
    CHECK(operate(FO_COPY, HOME L"\\a\\eins.txt\0", HOME L"\\a\\EINS.txt\0", FOF_MULTIDESTFILES) && content(HOME L"\\a\\eins.txt") == '1');
    CHECK(operate(FO_COPY, HOME L"\\fehlt\0", HOME L"\\b\0", 0) == 2);
    touch(HOME L"\\a\\eins.txt", '3');
    CHECK(!operate(FO_MOVE, HOME L"\\a\\eins.txt\0" HOME L"\\a\\tief\0", HOME L"\\b\0", 0) && content(HOME L"\\b\\eins.txt") == '3');
    CHECK(!THERE(HOME L"\\a\\tief") && content(HOME L"\\b\\tief\\zwei.txt") == '2');
    CHECK(!operate(FO_RENAME, HOME L"\\a\0", HOME L"\\c\0", 0) && THERE(HOME L"\\c") && !THERE(HOME L"\\a"));
    // Umbenennen ohne Ziel geht nicht, und nichts verschwindet dabei. Den Papierkorb prüft `pruefung papierkorb`.
    CHECK(operate(FO_RENAME, HOME L"\0", NULL, FOF_ALLOWUNDO) && THERE(HOME L"\\b\\eins.txt"));

    SHFILEINFOW info;
    HIMAGELIST images = (HIMAGELIST)SHGetFileInfoW(HOME L"\\b", 0, &info, sizeof info, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_DISPLAYNAME);
    int folder = info.iIcon;
    CHECK(images && ImageList_GetImageCount(images) > folder && !wcscmp(info.szDisplayName, L"b"));
    CHECK(SHGetFileInfoW(L"x.txt", FILE_ATTRIBUTE_NORMAL, &info, sizeof info, SHGFI_USEFILEATTRIBUTES | SHGFI_ICON | SHGFI_SYSICONINDEX));
    CHECK(info.iIcon != folder && info.hIcon && !SHGetFileInfoW(HOME L"\\fehlt", 0, &info, sizeof info, SHGFI_DISPLAYNAME));
    LPITEMIDLIST place;
    WCHAR path[MAX_PATH];
    CHECK(SHGetSpecialFolderLocation(NULL, CSIDL_PERSONAL, &place) == S_OK && SHGetPathFromIDListW(place, path));
    CHECK(!wcscmp(path, L"C:\\Benutzer\\Nutzer\\Dokumente"));
    BYTE strange[14] = { 12, 0, 1, 2 }; // eine Kennung, die nicht von uns kommt
    CHECK(!SHGetPathFromIDListW((LPITEMIDLIST)strange, path));

    CHECK(!operate(FO_DELETE, HOME L"\0", NULL, 0) && !THERE(HOME));
    CHECK(operate(FO_DELETE, L"C:\\Windows\\System32\\ntdll.dll\0", NULL, 0) && THERE(L"C:\\Windows\\System32\\ntdll.dll"));
    // Fehler von Windows stecken oft in einem HRESULT.
    WCHAR plain[80], packed[80];
    CHECK(FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM, NULL, 5, 0, plain, 80, NULL) && FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM, NULL,
        0x80070005, 0, packed, 80, NULL) && !wcscmp(plain, packed));
}

void start(void) {
    WNDCLASSW class = { 0, proc, 0, 0, GetModuleHandleW(NULL), 0, LoadCursor(NULL, IDC_ARROW), (HBRUSH)6, NULL, L"Leisten" };
    CHECK(RegisterClassW(&class));
    window = CreateWindowW(L"Leisten", L"Leisten", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, NULL, NULL, NULL, NULL);
    InitCommonControls();
    // Alt allein öffnet das Menü, AltGr (Bit 24) nicht.
    for (LPARAM extended = 0; extended < 2; extended++) {
        ASK(window, WM_SYSKEYDOWN, VK_MENU, 0x20380001 | extended << 24);
        ASK(window, WM_SYSKEYUP, VK_MENU, 0xc0380001 | extended << 24);
        CHECK(menus == 1);
    }
    test_list();
    test_bars();
    test_sheet();
    test_files();
    printf("Leisten geprüft\n");
    fflush(stdout);
    ExitProcess(0);
}
