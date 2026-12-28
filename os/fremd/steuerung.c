// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft comctl32, comdlg32, shell32 und was Programme wie PuTTY sonst brauchen. Übersetzt mit `sh steuerung.sh`.
#include <windows.h>
#include <commctrl.h>
#include <commdlg.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

#define CHECK(x) do { if (!(x)) { printf("%d: %s\n", __LINE__, #x); fflush(NULL); ExitProcess(1); } } while (0)

static HWND window, tree;
static char events[200];
static int veto, deleted;

// ---- Baumansicht ----

static LRESULT CALLBACK proc(HWND handle, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_NOTIFY && ((NMHDR *)second)->hwndFrom == tree) {
        NMTREEVIEWA *info = (NMTREEVIEWA *)second;
        CHECK(first == 7 && info->hdr.idFrom == 7);
        switch ((int)info->hdr.code) {
        case (int)TVN_SELCHANGINGA: strcat(events, "?"); return veto;
        case (int)TVN_SELCHANGEDA:
            sprintf(events + strlen(events), "s%d>%d/%d ", (int)info->itemOld.lParam, (int)info->itemNew.lParam, (int)info->action);
            break;
        case (int)TVN_ITEMEXPANDINGA: strcat(events, info->action == TVE_EXPAND ? "+" : "-"); return veto;
        case (int)TVN_ITEMEXPANDEDA: strcat(events, "e "); break;
        case (int)TVN_DELETEITEMA: deleted += (int)info->itemOld.lParam; break;
        case (int)TVN_GETDISPINFOA: lstrcpynA(((NMTVDISPINFOA *)second)->item.pszText, "gefragt", ((NMTVDISPINFOA *)second)->item.cchTextMax); break;
        case (int)TVN_KEYDOWN: strcat(events, "k"); break;
        }
        return 0;
    }
    return DefWindowProcA(handle, message, first, second);
}
static HTREEITEM insert(HTREEITEM parent, HTREEITEM after, const char *text, int data) {
    TVINSERTSTRUCTA item = { parent, after, { { TVIF_TEXT | TVIF_PARAM } } };
    item.item.pszText = (char *)text;
    item.item.lParam = data;
    return (HTREEITEM)SendMessageA(tree, TVM_INSERTITEMA, 0, (LPARAM)&item);
}
static const char *label(HTREEITEM item) {
    static char text[40];
    TVITEMA info = { TVIF_TEXT | TVIF_HANDLE, item };
    info.pszText = text;
    info.cchTextMax = 40;
    CHECK(SendMessageA(tree, TVM_GETITEMA, 0, (LPARAM)&info));
    return text;
}
#define NEXT(how, item) ((HTREEITEM)SendMessageA(tree, TVM_GETNEXTITEM, how, (LPARAM)(item)))
#define SEEN(text) (!strcmp(events, text) && (events[0] = 0, 1))

static void test_tree(void) {
    WNDCLASSA class = { 0, proc, 0, 0, GetModuleHandleA(NULL), 0, LoadCursor(NULL, IDC_ARROW), (HBRUSH)6, NULL, "Baum" };
    CHECK(RegisterClassA(&class));
    window = CreateWindowA("Baum", "Baum", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, NULL, NULL, NULL, NULL);
    INITCOMMONCONTROLSEX all = { sizeof all, ICC_TREEVIEW_CLASSES };
    CHECK(InitCommonControlsEx(&all));
    all.dwICC = ICC_NATIVEFNTCTL_CLASS; // gibt es noch nicht, das muss man erfahren
    CHECK(!InitCommonControlsEx(&all));
    tree = CreateWindowExA(WS_EX_CLIENTEDGE, WC_TREEVIEWA, "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | TVS_HASBUTTONS
        | TVS_LINESATROOT | TVS_SHOWSELALWAYS, 0, 0, 200, 120, window, (HMENU)7, NULL, NULL);
    CHECK(tree && !SendMessageA(tree, TVM_GETUNICODEFORMAT, 0, 0));

    HTREEITEM b = insert(TVI_ROOT, TVI_SORT, "Birne", 2), a = insert(TVI_ROOT, TVI_SORT, "apfel", 1);
    HTREEITEM c = insert(TVI_ROOT, TVI_LAST, "Citrön", 4), first = insert(TVI_ROOT, TVI_FIRST, "0", 8);
    HTREEITEM a1 = insert(a, TVI_LAST, "a1", 16), a3 = insert(a, TVI_LAST, "a3", 32), a2 = insert(a, a1, "a2", 64);
    CHECK(SendMessageA(tree, TVM_GETCOUNT, 0, 0) == 7);
    CHECK(NEXT(TVGN_ROOT, 0) == first && NEXT(TVGN_NEXT, first) == a && NEXT(TVGN_NEXT, a) == b && NEXT(TVGN_NEXT, b) == c);
    CHECK(!NEXT(TVGN_NEXT, c) && NEXT(TVGN_PREVIOUS, b) == a && NEXT(TVGN_CHILD, a) == a1 && NEXT(TVGN_NEXT, a1) == a2);
    CHECK(NEXT(TVGN_NEXT, a2) == a3 && NEXT(TVGN_PARENT, a3) == a && !NEXT(TVGN_PARENT, a));
    CHECK(!strcmp(label(c), "Citrön") && !insert((HTREEITEM)1234, TVI_LAST, "x", 0));
    // Dieselben Texte in UTF-16, und ein zu kleiner Puffer schneidet kein Zeichen durch.
    WCHAR wide[40];
    TVITEMW info = { TVIF_TEXT | TVIF_HANDLE | TVIF_PARAM | TVIF_CHILDREN, c, 0, 0, wide, 40 };
    CHECK(SendMessageW(tree, TVM_GETITEMW, 0, (LPARAM)&info) && !lstrcmpW(wide, L"Citr\u00f6n") && info.lParam == 4 && !info.cChildren);
    char tiny[7];
    TVITEMA cut = { TVIF_TEXT | TVIF_HANDLE, c, 0, 0, tiny, 6 };
    CHECK(SendMessageA(tree, TVM_GETITEMA, 0, (LPARAM)&cut) && !strcmp(tiny, "Citr"));

    // Auswahl: das Programm wird gefragt und darf ablehnen.
    CHECK(SendMessageA(tree, TVM_SELECTITEM, TVGN_CARET, (LPARAM)b) && SEEN("?s0>2/0 ") && NEXT(TVGN_CARET, 0) == b);
    veto = 1;
    CHECK(!SendMessageA(tree, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a) && SEEN("?") && NEXT(TVGN_CARET, 0) == b);
    CHECK(!SendMessageA(tree, WM_KEYDOWN, VK_UP, 0) && SEEN("k?") && NEXT(TVGN_CARET, 0) == b);
    veto = 0;
    // Pfeile: auf, aufklappen, hinein, und zuklappen nimmt die Auswahl mit nach oben.
    SendMessageA(tree, WM_KEYDOWN, VK_UP, 0);
    CHECK(SEEN("k?s2>1/2 "));
    SendMessageA(tree, WM_KEYDOWN, VK_RIGHT, 0);
    CHECK(SEEN("k+e ") && SendMessageA(tree, TVM_GETITEMSTATE, (WPARAM)a, TVIS_EXPANDED) == TVIS_EXPANDED);
    SendMessageA(tree, WM_KEYDOWN, VK_RIGHT, 0);
    CHECK(SEEN("k?s1>16/2 ") && NEXT(TVGN_NEXTVISIBLE, a) == a1 && NEXT(TVGN_NEXTVISIBLE, a3) == b);
    CHECK(SendMessageA(tree, TVM_EXPAND, TVE_COLLAPSE, (LPARAM)a) && SEEN("?s16>1/0 ") && NEXT(TVGN_NEXTVISIBLE, a) == b);
    SendMessageA(tree, WM_CHAR, 'c', 0);
    CHECK(SEEN("?s1>4/2 "));

    // Stellen: Klick auf das Dreieck klappt auf, auf den Text wählt aus.
    RECT place;
    *(HTREEITEM *)&place = a;
    CHECK(SendMessageA(tree, TVM_GETITEMRECT, TRUE, (LPARAM)&place));
    TVHITTESTINFO hit = { { place.left + 2, place.top + 2 } };
    CHECK((HTREEITEM)SendMessageA(tree, TVM_HITTEST, 0, (LPARAM)&hit) == a && hit.flags == TVHT_ONITEMLABEL && hit.hItem == a);
    SendMessageA(tree, WM_LBUTTONDOWN, 0, MAKELPARAM(place.left + 2, place.top + 2));
    CHECK(SEEN("?s4>1/1 "));
    SendMessageA(tree, WM_LBUTTONDOWN, 0, MAKELPARAM(place.left - 8, place.top + 2));
    CHECK(SEEN("+e ") && NEXT(TVGN_NEXTVISIBLE, a) == a1);
    hit.pt.y = 5000;
    CHECK(!SendMessageA(tree, TVM_HITTEST, 0, (LPARAM)&hit) && hit.flags == TVHT_BELOW);

    // Mehr Einträge als Platz: Die Auswahl bleibt im Bild.
    HTREEITEM last = 0;
    for (int i = 0; i < 40; i++) last = insert(TVI_ROOT, TVI_LAST, "viel", 0);
    CHECK(GetWindowLongA(tree, GWL_STYLE) & WS_VSCROLL);
    SendMessageA(tree, WM_KEYDOWN, VK_END, 0);
    CHECK(NEXT(TVGN_CARET, 0) == last && NEXT(TVGN_FIRSTVISIBLE, 0) != first && NEXT(TVGN_LASTVISIBLE, 0) == last);
    SendMessageA(tree, WM_VSCROLL, SB_TOP, 0);
    CHECK(NEXT(TVGN_FIRSTVISIBLE, 0) == first);

    // Löschen nimmt alles darunter mit, dabei erfährt das Programm jeden Eintrag.
    SendMessageA(tree, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a2);
    events[0] = 0;
    CHECK(SendMessageA(tree, TVM_DELETEITEM, 0, (LPARAM)a) && deleted == 1 + 16 + 32 + 64 && NEXT(TVGN_CARET, 0) == b);
    CHECK(SendMessageA(tree, TVM_GETCOUNT, 0, 0) == 43 && !SendMessageA(tree, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a1));
    HTREEITEM asked = insert(TVI_ROOT, TVI_LAST, LPSTR_TEXTCALLBACKA, 0);
    CHECK(!strcmp(label(asked), "gefragt"));
    UpdateWindow(tree);
    deleted = 0;
    DestroyWindow(window);
    CHECK(deleted == 2 + 4 + 8);
}

// ---- Fertige Dialoge: Ein Zeitgeber bedient sie, solange sie offen sind. ----

static const char *steps[8];
static int step, answer_box;
static VOID CALLBACK operate(HWND none, UINT message, UINT_PTR id, DWORD time) {
    HWND dialog = GetActiveWindow();
    const char *now = steps[step];
    if (!dialog || !now) return;
    step++;
    if (now[0] == '#') { // Zeile in der Liste doppelt anklicken
        LRESULT at = SendDlgItemMessageA(dialog, 12, LB_FINDSTRINGEXACT, -1, (LPARAM)(now + 1));
        CHECK(at >= 0);
        SendDlgItemMessageA(dialog, 12, LB_SETCURSEL, at, 0);
        PostMessageA(dialog, WM_COMMAND, MAKEWPARAM(12, LBN_DBLCLK), (LPARAM)GetDlgItem(dialog, 12));
    } else if (now[0] == '!') { // Antwort im Meldungsfenster
        answer_box++;
        PostMessageA(dialog, WM_COMMAND, atoi(now + 1), 0);
    } else if (now[0] == '-') { // darf nicht in der Liste stehen
        CHECK(SendDlgItemMessageA(dialog, 12, LB_FINDSTRINGEXACT, -1, (LPARAM)(now + 1)) == LB_ERR);
    } else {
        int number = strtol(now, (char **)&now, 10);
        if (*now == '=') SetDlgItemTextA(dialog, number, now + 1);
        else PostMessageA(dialog, WM_COMMAND, number, (LPARAM)GetDlgItem(dialog, number));
    }
}
#define STEPS(...) do { const char *all[8] = { __VA_ARGS__ }; memcpy(steps, all, sizeof all); step = answer_box = 0; } while (0)
static void touch(const char *path) {
    HANDLE file = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CHECK(file != INVALID_HANDLE_VALUE);
    CloseHandle(file);
}
#define FOLDER "C:\\Benutzer\\Nutzer\\Dialog"
static void test_dialogs(void) {
    CreateDirectoryA(FOLDER, NULL);
    CreateDirectoryA(FOLDER "\\Unten", NULL);
    touch(FOLDER "\\eins.txt");
    touch(FOLDER "\\Unten\\größer.log");
    UINT_PTR timer = SetTimer(NULL, 0, 20, operate);
    char path[260] = "", title[60];
    OPENFILENAMEA file = { sizeof file };
    file.lpstrFilter = "Text\0*.txt;*.md\0Alles\0*.*\0";
    file.nFilterIndex = 1;
    file.lpstrFile = path;
    file.nMaxFile = sizeof path;
    file.lpstrFileTitle = title;
    file.nMaxFileTitle = sizeof title;
    file.lpstrInitialDir = FOLDER;
    file.lpstrDefExt = "txt";
    file.Flags = OFN_FILEMUSTEXIST | OFN_OVERWRITEPROMPT;
    STEPS("#Unten\\", "-größer.log", "13=gibtesnicht", "1", "!1", "13=größer.log", "1");
    CHECK(GetOpenFileNameA(&file) && !strcmp(path, FOLDER "\\Unten\\größer.log") && !strcmp(title, "größer.log"));
    CHECK(answer_box == 1 && !strcmp(path + file.nFileOffset, "größer.log") && !strcmp(path + file.nFileExtension, "log"));
    // Speichern: Endung ergänzen, vor dem Ersetzen fragen
    strcpy(path, "eins");
    STEPS("1", "!7", "13=zwei", "1");
    CHECK(GetSaveFileNameA(&file) && answer_box == 1 && !strcmp(path, FOLDER "\\zwei.txt"));
    STEPS("13=../Dialog/drei.neu", "1");
    path[0] = 0;
    CHECK(GetSaveFileNameA(&file) && !strcmp(path, FOLDER "\\drei.neu"));
    STEPS("2");
    CHECK(!GetOpenFileNameA(&file) && CommDlgExtendedError() == 0);
    file.nMaxFile = 5;
    path[0] = 0;
    STEPS("13=eins.txt", "1");
    CHECK(!GetOpenFileNameA(&file) && CommDlgExtendedError() == FNERR_BUFFERTOOSMALL);
    CHECK(*(WORD *)path == strlen(FOLDER "\\eins.txt") + 1);

    COLORREF own[16] = { 0 };
    CHOOSECOLORA color = { sizeof color };
    color.rgbResult = RGB(1, 2, 3);
    color.lpCustColors = own;
    color.Flags = CC_RGBINIT;
    STEPS("21=200", "1");
    CHECK(ChooseColorA(&color) && color.rgbResult == RGB(1, 200, 3));
    LOGFONTA font = { -16 };
    strcpy(font.lfFaceName, "Courier New");
    CHOOSEFONTA choice = { sizeof choice };
    choice.lpLogFont = &font;
    choice.Flags = CF_INITTOLOGFONTSTRUCT | CF_FIXEDPITCHONLY | CF_SCREENFONTS;
    STEPS("11=5000", "1", "!1", "11=18", "1");
    CHECK(ChooseFontA(&choice) && answer_box == 1 && choice.iPointSize == 180 && font.lfHeight == -24);
    CHECK((font.lfPitchAndFamily & 3) == FIXED_PITCH);
    KillTimer(NULL, timer);
    DeleteFileA(FOLDER "\\Unten\\größer.log");
    DeleteFileA(FOLDER "\\eins.txt");
    CHECK(RemoveDirectoryA(FOLDER "\\Unten") && RemoveDirectoryA(FOLDER));
}

// ---- shell32 ----

static int split(const WCHAR *line, const WCHAR *expected) {
    int count;
    WCHAR **words = CommandLineToArgvW(line, &count), all[100] = L"";
    for (int i = 0; i < count; i++) {
        lstrcatW(all, words[i]);
        lstrcatW(all, L"|");
    }
    CHECK(words && !words[count]);
    LocalFree(words);
    return !lstrcmpW(all, expected);
}
static void test_shell(void) {
    CHECK(split(L"\"C:\\ein Ort\\a.exe\" b  \"c d\"\te", L"C:\\ein Ort\\a.exe|b|c d|e|"));
    CHECK(split(L"a \\\\x \"y\\\\\" \\\"z \"p\"\"q\" \"\"", L"a|\\\\x|y\\|\"z|p\"q||"));
    CHECK(split(L"a\\\"b c", L"a\\\"b|c|"));
    char path[260];
    CHECK(SHGetFolderPathA(NULL, CSIDL_APPDATA, NULL, 0, path) == S_OK && !strcmp(path, "C:\\Benutzer\\Nutzer\\AppData\\Roaming"));
    CHECK(SHGetFolderPathA(NULL, 0x77, NULL, 0, path) != S_OK);
    // Öffnen können wir noch nichts, das muss ein Fehler sein und kein stiller Erfolg.
    CHECK((INT_PTR)ShellExecuteA(NULL, "open", "C:\\Windows\\nichts", NULL, NULL, 1) == SE_ERR_FNF);
    CHECK((INT_PTR)ShellExecuteA(NULL, "open", "https://nyu.example/", NULL, NULL, 1) <= 32);
}

// ---- Tasten, Klassen, Reihenfolge der Nachrichten ----

static char order[60];
static LRESULT CALLBACK note(HWND handle, UINT message, WPARAM first, LPARAM second) {
    const char *mark = message == WM_NCCREATE ? "n" : message == WM_CREATE ? "c" : message == WM_SIZE ? "s" : message == WM_MOVE ? "m"
        : message == WM_SHOWWINDOW ? "w" : "";
    strcat(order, mark);
    return DefWindowProcA(handle, message, first, second);
}
static INT_PTR CALLBACK ansi_dialog(HWND dialog, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_SETTEXT) strcpy(events, (char *)second);
    return FALSE;
}
static void test_keys(void) {
    CHECK(MapVirtualKeyA('Z', 0) == 0x15 && MapVirtualKeyA(0x15, 1) == 'Z' && MapVirtualKeyA('Z', 2) == 'Z');
    CHECK(MapVirtualKeyA(VK_LEFT, 0) == 0x4b && MapVirtualKeyA(VK_RETURN, 2) == '\r');
    CHECK(VkKeyScanA('a') == 'A' && VkKeyScanA('A') == (0x100 | 'A') && VkKeyScanA('@') == (0x600 | 'Q') && VkKeyScanW(0x4e2d) == -1);
    BYTE keys[256] = { 0 };
    WCHAR text[4];
    char bytes[4] = { 0 };
    CHECK(ToUnicode('Q', 0x10, keys, text, 4, 0) == 1 && text[0] == 'q');
    keys[VK_SHIFT] = 0x80;
    CHECK(ToUnicode('2', 3, keys, text, 4, 0) == 1 && text[0] == '"');
    CHECK(ToAsciiEx(VK_OEM_1, 0x1a, keys, (WORD *)bytes, 0, 0) == 2 && !strcmp(bytes, "Ü"));
    keys[VK_SHIFT] = 0;
    keys[VK_CONTROL] = 0x80;
    CHECK(ToUnicode('C', 0x2e, keys, text, 4, 0) == 1 && text[0] == 3);
    keys[VK_MENU] = 0x80;
    CHECK(ToUnicode('Q', 0x10, keys, text, 4, 0) == 1 && text[0] == '@' && !ToUnicode(VK_LEFT, 0x4b, keys, text, 4, 0));
    char key[30];
    CHECK(GetKeyNameTextA(0x3b << 16, key, 30) == 2 && !strcmp(key, "F1"));
    keys[VK_CAPITAL] = 1;
    BYTE back[256];
    CHECK(SetKeyboardState(keys) && GetKeyboardState(back) && back[VK_MENU] & 0x80 && back[VK_CAPITAL] & 1 && !(back['Q'] & 0x80));
    memset(keys, 0, 256);
    SetKeyboardState(keys);
}
static void test_windows(void) {
    // Äußere Fenster erfahren ihre Größe erst beim ersten Anzeigen, die anderen sofort.
    WNDCLASSA class = { 0, note, 0, 0, NULL, 0, 0, (HBRUSH)6, NULL, "Folge" };
    CHECK(RegisterClassA(&class));
    HWND outer = CreateWindowA("Folge", "Außen", WS_OVERLAPPEDWINDOW, 10, 10, 300, 200, NULL, NULL, NULL, NULL);
    CHECK(outer && !strcmp(order, "nc"));
    ShowWindow(outer, SW_SHOWNOACTIVATE);
    CHECK(!strcmp(order, "ncwsm"));
    order[0] = 0;
    HWND inner = CreateWindowA("Folge", "Innen", WS_CHILD | WS_VISIBLE, 20, 30, 50, 40, outer, NULL, NULL, NULL);
    CHECK(!strncmp(order, "ncsm", 4));
    CHECK(FindWindowA("Folge", "Außen") == outer && !FindWindowA("Folge", "Innen") && FindWindowExA(outer, NULL, "folge", NULL) == inner);
    POINT point = { 25, 35 };
    CHECK(ChildWindowFromPointEx(outer, point, CWP_ALL) == inner);
    ShowWindow(inner, SW_HIDE);
    CHECK(ChildWindowFromPointEx(outer, point, CWP_SKIPINVISIBLE) == outer && ChildWindowFromPointEx(outer, point, CWP_ALL) == inner);
    ShowWindow(inner, SW_SHOW);
    ClientToScreen(outer, &point);
    CHECK(WindowFromPoint(point) == inner);
    // Die Klasse ändern gilt für alle ihre Fenster. Bei eingebauten gilt es im eigenen Programm, die Funktion nur für neue Fenster.
    CHECK(SetClassLongPtrA(inner, GCLP_HBRBACKGROUND, 16) == 6 && GetClassLongPtrA(outer, GCLP_HBRBACKGROUND) == 16);
    HWND button = CreateWindowA("BUTTON", "", WS_CHILD, 0, 0, 9, 9, outer, NULL, NULL, NULL);
    LONG_PTR before = GetWindowLongPtrA(button, GWLP_WNDPROC);
    ULONG_PTR builtin = SetClassLongPtrA(button, GCLP_WNDPROC, (LONG_PTR)note);
    CHECK(builtin && GetClassLongPtrA(button, GCLP_WNDPROC) == (ULONG_PTR)note && GetWindowLongPtrA(button, GWLP_WNDPROC) == before);
    HWND later = CreateWindowA("BUTTON", "", WS_CHILD, 0, 0, 9, 9, outer, NULL, NULL, NULL);
    CHECK(GetWindowLongPtrA(later, GWLP_WNDPROC) == (LONG_PTR)note);
    CHECK(SetClassLongPtrA(button, GCLP_WNDPROC, builtin) == (ULONG_PTR)note);
    DestroyWindow(outer);

    // Ein Dialog, den ein Programm mit A anlegt, bekommt seine Texte auch so, selbst mit eigener Klasse.
    class.lpfnWndProc = DefDlgProcA;
    class.cbWndExtra = DLGWINDOWEXTRA;
    class.lpszClassName = "D";
    CHECK(RegisterClassA(&class));
    static const struct { DLGTEMPLATE head; WORD rest[5]; } __declspec(align(4)) template
        = { { WS_POPUP | WS_CAPTION, 0, 0, 0, 0, 100, 50 }, { 0, 'D', 0, 0, 0 } };
    HWND dialog = CreateDialogIndirectParamA(NULL, &template.head, NULL, ansi_dialog, 0);
    CHECK(dialog && SetWindowTextA(dialog, "Größe") && !strcmp(events, "Größe"));
    char title[20];
    CHECK(GetWindowTextA(dialog, title, 20) && !strcmp(title, "Größe") && SendMessageA(dialog, WM_NOTIFYFORMAT, 0, NF_QUERY) == NFR_ANSI);
    DestroyWindow(dialog);
    events[0] = 0;
}
static void test_drawing(void) {
    HDC dc = CreateCompatibleDC(NULL);
    struct { LOGPALETTE head; PALETTEENTRY more[2]; } colors = { { 0x300, 3, { { 1, 2, 3, 0 } } }, { { 200, 0, 0, 0 }, { 0, 0, 200, 0 } } };
    HPALETTE palette = CreatePalette(&colors.head), old = SelectPalette(dc, palette, FALSE);
    CHECK(old == GetStockObject(DEFAULT_PALETTE) && GetObjectType(palette) == OBJ_PAL);
    CHECK(SelectPalette(dc, old, FALSE) == palette && GetNearestPaletteIndex(palette, RGB(180, 10, 0)) == 1);
    PALETTEENTRY one = { 9, 9, 9, 0 }, back[4];
    CHECK(SetPaletteEntries(palette, 2, 5, &one) == 1 && GetPaletteEntries(palette, 1, 4, back) == 2 && back[1].peRed == 9);
    DeleteObject(palette);
    // Breiten: jede Funktion muss dasselbe sagen.
    SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
    INT width, fits, sums[8];
    ABC abc;
    SIZE size, part;
    CHECK(GetCharWidthA(dc, 'W', 'W', &width) && GetCharABCWidthsA(dc, 'W', 'W', &abc) && abc.abcA + (int)abc.abcB + abc.abcC == width);
    GetTextExtentPoint32A(dc, "aWü", 4, &size);
    CHECK(GetTextExtentExPointA(dc, "aWüx", 5, size.cx, &fits, sums, &part) && fits == 4 && sums[1] - sums[0] == width);
    CHECK(sums[2] == size.cx && sums[3] == size.cx && part.cx > size.cx);
    WCHAR glyphs[3];
    INT steps[3];
    GCP_RESULTSW result = { sizeof result };
    result.lpDx = steps;
    result.lpGlyphs = glyphs;
    result.nGlyphs = 3;
    CHECK(LOWORD(GetCharacterPlacementW(dc, L"aW", 2, 0, &result, 0)) == sums[1] && result.nGlyphs == 2 && steps[1] == width);
    CHARSETINFO set;
    CHECK(TranslateCharsetInfo((DWORD *)(ULONG_PTR)ANSI_CHARSET, &set, TCI_SRCCHARSET) && set.ciACP == 1252);
    DeleteDC(dc);
}

void start(void) {
    test_drawing();
    test_keys();
    test_windows();
    test_tree();
    test_dialogs();
    test_shell();
    printf("Steuerung geprüft\n");
    fflush(NULL);
    ExitProcess(0);
}
