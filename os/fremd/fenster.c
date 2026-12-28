// SPDX-License-Identifier: GPL-2.0-or-later
// Gewöhnliches Windows-Programm mit Fenster, übersetzt mit fremdem Compiler und fremden Windows-Headern (`fenster.sh`).
// "fenster" zeigt es, "fenster pruefen" testet user32 und gdi32.
#define UNICODE
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { NAME = 100, GREET, COUNT, FAT, RED, GREEN, BLUE, NOTES, CLEAR, PAPER, LOG, OPTIONS = 120, LEAVE };
static HWND name, count_button, log_list;
static HFONT title_font;
static HBITMAP drawing;
static HDC canvas;
static int clicks, last_x, last_y;
static const RECT area = { 300, 60, 620, 300 };

static COLORREF chosen(HWND window) {
    if (IsDlgButtonChecked(window, RED)) return RGB(217, 45, 68);
    if (IsDlgButtonChecked(window, GREEN)) return RGB(42, 145, 90);
    return RGB(52, 100, 200);
}

static void note(const char *text) {
    int at = (int)SendMessageA(log_list, LB_ADDSTRING, 0, (LPARAM)text);
    SendMessage(log_list, LB_SETCURSEL, at, 0);
    printf("%s\n", text);
    fflush(stdout);
}
static const WCHAR *papers[] = { L"Weiß", L"Liniert", L"Kariert" };
static INT_PTR CALLBACK options(HWND dialog, UINT message, WPARAM first, LPARAM second) {
    HWND window = GetParent(dialog);
    if (message == WM_INITDIALOG) {
        WCHAR title[100];
        GetWindowText(window, title, 100);
        SetDlgItemText(dialog, 301, title);
        for (int i = 0; i < 3; i++) SendDlgItemMessage(dialog, 302, CB_ADDSTRING, 0, (LPARAM)papers[i]);
        SendDlgItemMessage(dialog, 302, CB_SETCURSEL, SendDlgItemMessage(window, PAPER, CB_GETCURSEL, 0, 0), 0);
        CheckRadioButton(dialog, 303, 304, 303);
        return TRUE;
    }
    if (message == WM_COMMAND && LOWORD(first) == IDOK) {
        WCHAR title[100];
        GetDlgItemText(dialog, 301, title, 100);
        SetWindowText(window, title);
        SendDlgItemMessage(window, PAPER, CB_SETCURSEL, SendDlgItemMessage(dialog, 302, CB_GETCURSEL, 0, 0), 0);
        InvalidateRect(window, &area, FALSE);
        EndDialog(dialog, 1);
        return TRUE;
    }
    if (message == WM_COMMAND && LOWORD(first) == IDCANCEL) return EndDialog(dialog, 0);
    return FALSE;
}
static LRESULT CALLBACK proc(HWND window, UINT message, WPARAM first, LPARAM second) {
    switch (message) {
    case WM_CREATE: {
        HINSTANCE instance = ((CREATESTRUCT *)second)->hInstance;
        #define PART(class, text, style, x, y, w, h, id) CreateWindow(class, text, WS_CHILD | WS_VISIBLE | (style), \
            x, y, w, h, window, (HMENU)(INT_PTR)(id), instance, NULL)
        PART(L"STATIC", L"Dein Name", 0, 24, 62, 200, 20, -1);
        name = PART(L"EDIT", L"", WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL, 24, 84, 240, 32, NAME);
        PART(L"BUTTON", L"Begrüßen", WS_TABSTOP | BS_DEFPUSHBUTTON, 24, 126, 114, 32, GREET);
        count_button = PART(L"BUTTON", L"Zähler: 0", WS_TABSTOP, 150, 126, 114, 32, COUNT);
        PART(L"BUTTON", L"Dicker Stift", WS_TABSTOP | BS_AUTOCHECKBOX, 24, 172, 200, 24, FAT);
        PART(L"BUTTON", L"Rot", WS_TABSTOP | WS_GROUP | BS_AUTORADIOBUTTON, 24, 202, 70, 24, RED);
        PART(L"BUTTON", L"Grün", BS_AUTORADIOBUTTON, 100, 202, 70, 24, GREEN);
        PART(L"BUTTON", L"Blau", BS_AUTORADIOBUTTON, 180, 202, 70, 24, BLUE);
        PART(L"BUTTON", L"Zeichnung löschen", WS_TABSTOP | WS_GROUP, 24, 268, 240, 32, CLEAR);
        PART(L"EDIT", L"Notizen über\r\nmehrere Zeilen", WS_BORDER | WS_VSCROLL | WS_TABSTOP | ES_MULTILINE, 24, 316, 380, 84, NOTES);
        HWND paper = PART(L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST, 24, 232, 240, 200, PAPER);
        for (int i = 0; i < 3; i++) SendMessage(paper, CB_ADDSTRING, 0, (LPARAM)papers[i]);
        SendMessage(paper, CB_SETCURSEL, 0, 0);
        log_list = PART(L"LISTBOX", L"", WS_BORDER | WS_VSCROLL | WS_TABSTOP | LBS_NOTIFY, 416, 316, 204, 84, LOG);
        CheckRadioButton(window, RED, BLUE, BLUE);
        HDC dc = GetDC(window);
        canvas = CreateCompatibleDC(dc);
        drawing = CreateCompatibleBitmap(dc, area.right - area.left, area.bottom - area.top);
        ReleaseDC(window, dc);
        SelectObject(canvas, drawing);
        PatBlt(canvas, 0, 0, 1000, 1000, WHITENESS);
        title_font = CreateFont(-24, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Segoe UI");
        SetFocus(name);
        return 0;
    }
    case WM_COMMAND:
        switch (LOWORD(first)) {
        case GREET: {
            WCHAR text[100], greeting[140];
            char bytes[400];
            GetWindowText(name, text, 100);
            lstrcpyW(greeting, L"Hallo ");
            lstrcatW(greeting, text[0] ? text : L"Welt");
            lstrcatW(greeting, L"!");
            WideCharToMultiByte(CP_UTF8, 0, greeting, -1, bytes, sizeof bytes, NULL, NULL);
            printf("Fenster sagt: %s\n", bytes);
            fflush(stdout);
            int answer = MessageBox(window, greeting, L"Begrüßung", MB_OKCANCEL | MB_ICONINFORMATION);
            printf("Antwort: %d\n", answer);
            fflush(stdout);
            break;
        }
        case COUNT: {
            char text[40];
            sprintf(text, "Zähler: %d", ++clicks);
            SetWindowTextA(count_button, text);
            note(text);
            break;
        }
        case PAPER:
            if (HIWORD(first) == CBN_SELCHANGE) {
                char line[40];
                sprintf(line, "Papier: %d", (int)SendMessage((HWND)second, CB_GETCURSEL, 0, 0));
                note(line);
                InvalidateRect(window, &area, FALSE);
            }
            break;
        case OPTIONS:
            note(DialogBox(GetModuleHandle(NULL), MAKEINTRESOURCE(1), window, options) ? "Eigenschaften: OK" : "Eigenschaften: Abbruch");
            break;
        case LEAVE:
            SendMessage(window, WM_CLOSE, 0, 0);
            break;
        // Aus dem Menü sind es Befehle, von den Knöpfen selbst ist schon alles eingestellt.
        case FAT:
            if (!second || HIWORD(first) == 1) CheckDlgButton(window, FAT, !IsDlgButtonChecked(window, FAT));
            break;
        case RED: case GREEN: case BLUE:
            if (!second) {
                CheckRadioButton(window, RED, BLUE, LOWORD(first));
                note("Farbe gewählt");
            }
            break;
        case CLEAR:
            note("Zeichnung gelöscht");
            PatBlt(canvas, 0, 0, 1000, 1000, WHITENESS);
            InvalidateRect(window, &area, FALSE);
            break;
        }
        return 0;
    case WM_INITMENU:
        CheckMenuItem((HMENU)first, FAT, IsDlgButtonChecked(window, FAT) ? MF_CHECKED : MF_UNCHECKED);
        for (int i = RED; i <= BLUE; i++)
            if (IsDlgButtonChecked(window, i)) CheckMenuRadioItem((HMENU)first, RED, BLUE, i, MF_BYCOMMAND);
        return 0;
    case WM_LBUTTONDOWN: {
        POINT at = { (short)LOWORD(second), (short)HIWORD(second) };
        if (PtInRect(&area, at)) {
            SetCapture(window);
            last_x = at.x, last_y = at.y;
        }
        return 0;
    }
    case WM_MOUSEMOVE:
        if (GetCapture() == window) {
            int x = (short)LOWORD(second), y = (short)HIWORD(second);
            HPEN pen = CreatePen(PS_SOLID, IsDlgButtonChecked(window, FAT) ? 9 : 3, chosen(window));
            HGDIOBJ old = SelectObject(canvas, pen);
            MoveToEx(canvas, last_x - area.left, last_y - area.top, NULL);
            LineTo(canvas, x - area.left, y - area.top);
            DeleteObject(SelectObject(canvas, old));
            last_x = x, last_y = y;
            InvalidateRect(window, &area, FALSE);
        }
        return 0;
    case WM_LBUTTONUP:
        if (GetCapture() == window) {
            ReleaseCapture();
            int painted = 0;
            for (int y = 0; y < area.bottom - area.top; y += 2)
                for (int x = 0; x < area.right - area.left; x += 2)
                    painted += GetPixel(canvas, x, y) != RGB(255, 255, 255);
            printf("Gezeichnet: %s\n", painted > 50 ? "ja" : "nein");
            fflush(stdout);
        }
        return 0;
    case WM_PAINT: {
        PAINTSTRUCT paint;
        HDC dc = BeginPaint(window, &paint);
        HGDIOBJ old = SelectObject(dc, title_font);
        SetBkMode(dc, TRANSPARENT);
        TextOut(dc, 24, 16, L"Ein echtes Windows-Programm", 27);
        SelectObject(dc, old);
        BitBlt(dc, area.left, area.top, area.right - area.left, area.bottom - area.top, canvas, 0, 0, SRCCOPY);
        int paper = (int)SendDlgItemMessage(window, PAPER, CB_GETCURSEL, 0, 0);
        HBRUSH ink = CreateSolidBrush(RGB(200, 215, 240));
        for (int at = 20; paper > 0 && at < area.right - area.left; at += 20) {
            // Linien nur dort, wo das Papier noch weiß ist
            HGDIOBJ before = SelectObject(dc, ink);
            if (at < area.bottom - area.top) PatBlt(dc, area.left, area.top + at, area.right - area.left, 1, 0xA000C9);
            if (paper == 2) PatBlt(dc, area.left + at, area.top, 1, area.bottom - area.top, 0xA000C9);
            SelectObject(dc, before);
        }
        DeleteObject(ink);
        FrameRect(dc, &area, GetSysColorBrush(COLOR_BTNSHADOW));
        EndPaint(window, &paint);
        return 0;
    }
    case WM_DESTROY:
        DeleteObject(title_font);
        DeleteDC(canvas);
        DeleteObject(drawing);
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProc(window, message, first, second);
}

static int show(void) {
    HINSTANCE instance = GetModuleHandle(NULL);
    WNDCLASS class = { .lpfnWndProc = proc, .hInstance = instance, .hCursor = LoadCursor(NULL, IDC_ARROW),
        .hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1), .lpszClassName = L"Vorschau", .hIcon = LoadIcon(instance, MAKEINTRESOURCE(1)),
        .lpszMenuName = MAKEINTRESOURCE(1) };
    RegisterClass(&class);
    DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    RECT size = { 0, 0, 644, 424 };
    AdjustWindowRect(&size, style, TRUE);
    HWND window = CreateWindow(L"Vorschau", L"Vorschau", style, 200, 120, size.right - size.left,
        size.bottom - size.top, NULL, NULL, instance, NULL);
    if (!window) return 1;
    ShowWindow(window, SW_SHOWDEFAULT);
    UpdateWindow(window);
    RECT inside;
    GetClientRect(window, &inside);
    POINT corner = { 0, 0 };
    ClientToScreen(window, &corner);
    printf("Fenster offen: %ld x %ld bei %ld, %ld\n", inside.right, inside.bottom, corner.x, corner.y);
    fflush(stdout);
    HACCEL keys = LoadAccelerators(instance, MAKEINTRESOURCE(1));
    MSG message;
    while (GetMessage(&message, NULL, 0, 0) > 0) {
        if (TranslateAccelerator(window, keys, &message)) continue;
        if (IsDialogMessage(window, &message)) continue;
        TranslateMessage(&message);
        DispatchMessage(&message);
    }
    printf("Fenster zu\n");
    fflush(stdout);
    return (int)message.wParam;
}

// ---- Prüfungen ----

#define CHECK(what) do { if (!(what)) { printf("Fehler in Zeile %d: %s\n", __LINE__, #what); fflush(stdout); \
    ExitProcess(1); } } while (0)

static char history[400];
static int painted, timers, sent_from_thread;
static WPARAM size_kind;
static LRESULT CALLBACK watch(HWND window, UINT message, WPARAM first, LPARAM second) {
    const char *mark = NULL;
    switch (message) {
    case WM_NCCREATE: mark = "n"; break;
    case WM_CREATE: {
        CREATESTRUCT *create = (CREATESTRUCT *)second;
        CHECK(create->lpCreateParams == (void *)0x1234 && create->cx == 300 && create->cy == 200);
        CHECK(!lstrcmpW(create->lpszName, L"Prüfling") && !lstrcmpW(create->lpszClass, L"Beobachter"));
        CHECK(create->x == 40 && create->y == 50 && create->hInstance == GetModuleHandle(NULL));
        mark = "c";
        break;
    }
    case WM_SIZE: mark = "s"; size_kind = first; break;
    case WM_MOVE: mark = "m"; break;
    case WM_SHOWWINDOW: mark = first ? "S" : "H"; break;
    case WM_CLOSE: mark = "C"; break;
    case WM_DESTROY: mark = "D"; break;
    case WM_NCDESTROY: mark = "N"; break;
    case WM_TIMER: timers++; break;
    case WM_USER: return first + second;
    case WM_USER + 1: sent_from_thread = GetCurrentThreadId() != first; return 4711;
    case WM_PAINT: {
        PAINTSTRUCT paint;
        HDC dc = BeginPaint(window, &paint);
        CHECK(dc && paint.hdc == dc);
        painted++;
        RECT r = { 10, 10, 20, 20 };
        FillRect(dc, &r, (HBRUSH)GetStockObject(BLACK_BRUSH));
        CHECK(GetPixel(dc, 10, 10) == 0 || !PtVisible(dc, 10, 10));
        EndPaint(window, &paint);
        return 0;
    }
    }
    if (mark && strlen(history) < sizeof history - 2) strcat(history, mark);
    return DefWindowProc(window, message, first, second);
}
static void pump(void) {
    MSG message;
    while (PeekMessage(&message, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&message);
        DispatchMessage(&message);
    }
}
static DWORD WINAPI other(void *window) {
    LRESULT answer = SendMessage(window, WM_USER + 1, GetCurrentThreadId(), 0);
    PostMessage(window, WM_USER + 2, 99, -5);
    return (DWORD)answer;
}
static HWND make(const WCHAR *class, const WCHAR *text, DWORD style, int id, HWND parent) {
    HWND window = CreateWindow(class, text, WS_CHILD | WS_VISIBLE | style, 10, 60, 100, 30, parent,
        (HMENU)(INT_PTR)id, NULL, NULL);
    CHECK(window);
    return window;
}
static LRESULT CALLBACK ansi(HWND window, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_CREATE) CHECK(!strcmp(((CREATESTRUCTA *)second)->lpszName, "Tür"));
    if (message == WM_SETTEXT) CHECK(!strcmp((char *)second, "Öl €"));
    return DefWindowProcA(window, message, first, second);
}

static void test_windows(void) {
    WNDCLASSEX class = { sizeof class, CS_DBLCLKS, watch, 0, 24, GetModuleHandle(NULL), NULL,
        LoadCursor(NULL, IDC_CROSS), (HBRUSH)(COLOR_WINDOW + 1), NULL, L"Beobachter", NULL };
    CHECK(RegisterClassEx(&class));
    CHECK(!RegisterClassEx(&class) && GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
    CHECK(!CreateWindow(L"Gibt es nicht", L"", 0, 0, 0, 9, 9, NULL, NULL, NULL, NULL));
    CHECK(GetLastError() == ERROR_CANNOT_FIND_WND_CLASS);
    WNDCLASSEX copy = { sizeof copy };
    CHECK(GetClassInfoEx(NULL, L"beobachter", &copy) && copy.lpfnWndProc == watch && copy.cbWndExtra == 24);
    HWND window = CreateWindow(L"Beobachter", L"Prüfling", WS_OVERLAPPEDWINDOW, 40, 50, 300, 200, NULL, NULL,
        GetModuleHandle(NULL), (void *)0x1234);
    CHECK(window && !strcmp(history, "nc") && !IsWindowVisible(window)); // die Größe kommt erst beim Anzeigen
    RECT r, inside;
    CHECK(GetWindowRect(window, &r) && r.left == 40 && r.top == 50 && r.right == 340 && r.bottom == 250);
    CHECK(GetClientRect(window, &inside) && !inside.left && !inside.top);
    RECT back = { 0, 0, inside.right, inside.bottom };
    CHECK(AdjustWindowRect(&back, WS_OVERLAPPEDWINDOW, FALSE) && back.right - back.left == 300
        && back.bottom - back.top == 200);
    WCHAR text[50];
    char bytes[50];
    CHECK(GetWindowText(window, text, 50) == 8 && !lstrcmpW(text, L"Prüfling"));
    CHECK(GetWindowText(window, text, 4) == 3 && !lstrcmpW(text, L"Prü"));
    CHECK(GetWindowTextA(window, bytes, 50) == 9 && !strcmp(bytes, "Prüfling"));
    CHECK(GetClassName(window, text, 50) == 10 && !lstrcmpW(text, L"Beobachter"));
    SetWindowLongPtr(window, 16, 0x1122334455667788);
    SetWindowLongPtr(window, GWLP_USERDATA, -7);
    CHECK(GetWindowLongPtr(window, 16) == 0x1122334455667788 && GetWindowLongPtr(window, GWLP_USERDATA) == -7);
    SetLastError(0);
    CHECK(!GetWindowLongPtr(window, 24) && GetLastError());
    CHECK(SendMessage(window, WM_USER, 5, -8) == -3);

    history[0] = 0;
    CHECK(!ShowWindow(window, SW_SHOW) && IsWindowVisible(window) && history[0] == 'S' && strchr(history, 's'));
    UpdateWindow(window);
    CHECK(painted == 1);
    InvalidateRect(window, NULL, TRUE);
    InvalidateRect(window, NULL, TRUE);
    pump();
    CHECK(painted == 2 && !GetUpdateRect(window, NULL, FALSE));
    history[0] = 0;
    CHECK(SetWindowPos(window, NULL, 60, 70, 320, 220, SWP_NOZORDER));
    CHECK(strchr(history, 's') && strchr(history, 'm'));
    GetWindowRect(window, &r);
    CHECK(r.left == 60 && r.top == 70 && r.right == 380 && r.bottom == 290);
    ShowWindow(window, SW_MAXIMIZE);
    CHECK(IsZoomed(window) && size_kind == SIZE_MAXIMIZED);
    ShowWindow(window, SW_RESTORE);
    GetWindowRect(window, &r);
    CHECK(!IsZoomed(window) && r.left == 60 && r.right == 380);
    POINT point = { 0, 0 };
    ClientToScreen(window, &point);
    CHECK(point.x >= 60 && point.y > 90);
    ScreenToClient(window, &point);
    CHECK(!point.x && !point.y);

    // Kindfenster
    HWND child = CreateWindow(L"STATIC", L"Kind", WS_CHILD | WS_VISIBLE, 30, 40, 50, 20, window, (HMENU)7, NULL, NULL);
    CHECK(child && GetParent(child) == window && GetDlgItem(window, 7) == child && IsChild(window, child));
    CHECK(GetWindow(window, GW_CHILD) == child && GetAncestor(child, GA_ROOT) == window);
    CHECK(MapWindowPoints(child, window, &point, 1) && point.x == 30 && point.y == 40);
    ShowWindow(window, SW_HIDE);
    CHECK(!IsWindowVisible(child));
    ShowWindow(window, SW_SHOW);
    DestroyWindow(child);
    CHECK(!IsWindow(child) && !GetDlgItem(window, 7));

    // Nachrichten der Reihe nach, gefiltert, und das Ende
    MSG message;
    pump();
    PostMessage(window, WM_USER + 10, 1, 2);
    PostMessage(window, WM_USER + 11, 3, -4);
    CHECK(PeekMessage(&message, window, WM_USER + 11, WM_USER + 11, PM_NOREMOVE) && message.lParam == -4);
    CHECK(GetMessage(&message, NULL, 0, 0) && message.message == WM_USER + 10 && message.hwnd == window);
    CHECK(GetMessage(&message, NULL, 0, 0) && message.message == WM_USER + 11 && message.wParam == 3);
    CHECK(!PeekMessage(&message, NULL, 0, 0, PM_REMOVE));
    PostQuitMessage(42);
    PostMessage(window, WM_USER + 12, 0, 0);
    CHECK(GetMessage(&message, NULL, 0, 0) && message.message == WM_USER + 12); // zuerst alles andere
    CHECK(!GetMessage(&message, NULL, 0, 0) && message.wParam == 42);

    // Timer: ohne Eile, aber sie kommen
    DWORD start = GetTickCount();
    CHECK(SetTimer(window, 3, 20, NULL) == 3);
    while (timers < 5 && GetMessage(&message, NULL, 0, 0) > 0) DispatchMessage(&message);
    CHECK(GetTickCount() - start >= 80);
    CHECK(KillTimer(window, 3) && !KillTimer(window, 3));

    // Aus einem anderen Thread
    HANDLE thread = CreateThread(NULL, 0, other, window, 0, NULL);
    CHECK(GetMessage(&message, NULL, WM_USER, WM_USER + 100) && message.message == WM_USER + 2);
    CHECK(message.wParam == 99 && message.lParam == -5 && sent_from_thread);
    DWORD code = 0;
    WaitForSingleObject(thread, INFINITE);
    CHECK(GetExitCodeThread(thread, &code) && code == 4711);

    history[0] = 0;
    SendMessage(window, WM_CLOSE, 0, 0);
    CHECK(strstr(history, "C") && strstr(history, "DN") && !IsWindow(window));
    CHECK(!SendMessage(window, WM_USER, 1, 1) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    CHECK(UnregisterClass(L"Beobachter", GetModuleHandle(NULL)));

    // Fenster mit 8-Bit-Texten
    WNDCLASSA narrow = { .lpfnWndProc = ansi, .lpszClassName = "Schmal" };
    CHECK(RegisterClassA(&narrow));
    window = CreateWindowA("Schmal", "Tür", WS_POPUP, 0, 0, 50, 50, NULL, NULL, NULL, NULL);
    CHECK(window && !IsWindowUnicode(window));
    CHECK(SetWindowText(window, L"Öl €") && GetWindowText(window, text, 50) == 4 && !lstrcmpW(text, L"Öl €"));
    DestroyWindow(window);
}

static int commands[8], count_of_commands;
static LRESULT CALLBACK parent_proc(HWND window, UINT message, WPARAM first, LPARAM second) {
    if (message == WM_COMMAND && count_of_commands < 8) commands[count_of_commands++] = (int)first;
    return DefWindowProc(window, message, first, second);
}
static void type(HWND window, const WCHAR *text) {
    for (; *text; text++) SendMessage(window, WM_CHAR, *text, 0);
}
static void test_controls(void) {
    WNDCLASS class = { .lpfnWndProc = parent_proc, .lpszClassName = L"Eltern", .hbrBackground = (HBRUSH)(COLOR_BTNFACE + 1) };
    CHECK(RegisterClass(&class));
    HWND window = CreateWindow(L"Eltern", L"Elemente", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 50, 400, 300, NULL, NULL,
        NULL, NULL);
    HWND button = make(L"BUTTON", L"&Los", WS_TABSTOP, 1, window);
    SendMessage(button, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(5, 5));
    CHECK(GetCapture() == button && (SendMessage(button, BM_GETSTATE, 0, 0) & BST_PUSHED));
    SendMessage(button, WM_LBUTTONUP, 0, MAKELPARAM(5, 5));
    CHECK(count_of_commands == 1 && commands[0] == MAKEWPARAM(1, BN_CLICKED) && !GetCapture());
    // Loslassen daneben ist kein Klick.
    SendMessage(button, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(5, 5));
    SendMessage(button, WM_LBUTTONUP, 0, MAKELPARAM(-5, 5));
    CHECK(count_of_commands == 1);
    HWND box = make(L"BUTTON", L"Kasten", WS_TABSTOP | BS_AUTOCHECKBOX, 2, window);
    SendMessage(box, BM_CLICK, 0, 0);
    CHECK(IsDlgButtonChecked(window, 2) == BST_CHECKED);
    SendMessage(box, BM_CLICK, 0, 0);
    CHECK(IsDlgButtonChecked(window, 2) == BST_UNCHECKED);
    HWND one = make(L"BUTTON", L"A", WS_GROUP | BS_AUTORADIOBUTTON, 3, window);
    HWND two = make(L"BUTTON", L"B", BS_AUTORADIOBUTTON, 4, window);
    HWND three = make(L"BUTTON", L"C", WS_GROUP | BS_AUTORADIOBUTTON, 5, window);
    SendMessage(one, BM_CLICK, 0, 0);
    SendMessage(three, BM_CLICK, 0, 0);
    SendMessage(two, BM_CLICK, 0, 0);
    CHECK(!IsDlgButtonChecked(window, 3) && IsDlgButtonChecked(window, 4) && IsDlgButtonChecked(window, 5));

    HWND edit = make(L"EDIT", L"", WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL, 6, window);
    WCHAR text[100];
    count_of_commands = 0;
    SetFocus(edit);
    CHECK(GetFocus() == edit && commands[0] == MAKEWPARAM(6, EN_SETFOCUS));
    type(edit, L"Grüße 😀x\b\b!");
    GetWindowText(edit, text, 100);
    CHECK(!lstrcmpW(text, L"Grüße !")); // Die Rücktaste löscht das ganze Zeichen.
    CHECK(SendMessage(edit, EM_GETMODIFY, 0, 0));
    SendMessage(edit, EM_SETSEL, 0, 5);
    DWORD from = 9, to = 9;
    SendMessage(edit, EM_GETSEL, (WPARAM)&from, (LPARAM)&to);
    CHECK(from == 0 && to == 5);
    SendMessage(edit, WM_CUT, 0, 0);
    SendMessage(edit, EM_SETSEL, -1, 0);
    SendMessage(edit, WM_KEYDOWN, VK_END, 0);
    SendMessage(edit, WM_PASTE, 0, 0);
    GetWindowText(edit, text, 100);
    CHECK(!lstrcmpW(text, L" !Grüße"));
    SendMessage(edit, EM_LIMITTEXT, 8, 0);
    type(edit, L"abc");
    CHECK(GetWindowTextLength(edit) == 8);
    SendMessageA(edit, WM_SETTEXT, 0, (LPARAM)"äöü");
    CHECK(GetWindowText(edit, text, 100) == 3 && !lstrcmpW(text, L"äöü"));
    SetDlgItemInt(window, 6, (UINT)-17, TRUE);
    BOOL valid = FALSE;
    CHECK((int)GetDlgItemInt(window, 6, &valid, TRUE) == -17 && valid);
    CHECK(!GetDlgItemInt(window, 6, &valid, FALSE) && !valid);
    HWND secret = make(L"EDIT", L"geheim", ES_PASSWORD, 7, window);
    SendMessage(secret, EM_SETSEL, 0, -1);
    SendMessage(secret, WM_COPY, 0, 0);
    SetWindowText(edit, L"");
    SendMessage(edit, WM_PASTE, 0, 0);
    GetWindowText(edit, text, 100);
    CHECK(!wcsstr(text, L"geheim")); // Kennwörter lassen sich nicht kopieren.

    HWND many = make(L"EDIT", L"eins\r\nzwei\r\ndrei", ES_MULTILINE | ES_AUTOHSCROLL, 8, window);
    CHECK(SendMessage(many, EM_GETLINECOUNT, 0, 0) == 3 && SendMessage(many, EM_LINEINDEX, 1, 0) == 6);
    CHECK(SendMessage(many, EM_LINEFROMCHAR, 13, 0) == 2 && SendMessage(many, EM_LINELENGTH, 7, 0) == 4);
    text[0] = 50;
    CHECK(SendMessage(many, EM_GETLINE, 1, (LPARAM)text) == 4 && text[0] == 'z' && text[3] == 'i');
    SendMessage(many, EM_SETSEL, 1, 1);
    SendMessage(many, WM_KEYDOWN, VK_DOWN, 0);
    SendMessage(many, EM_GETSEL, (WPARAM)&from, (LPARAM)&to);
    CHECK(from == to && from >= 6 && from <= 8);
    // Bricht lange Zeilen um, auch ohne Leerzeichen.
    HWND wrap = make(L"EDIT", L"ein langer Text, der so nicht in eine Zeile passt Donaudampfschifffahrtsgesellschaft",
        ES_MULTILINE, 9, window);
    CHECK(SendMessage(wrap, EM_GETLINECOUNT, 0, 0) > 4);

    CHECK(GetNextDlgTabItem(window, button, FALSE) == box && GetNextDlgTabItem(window, button, TRUE) == edit);
    MSG tab = { edit, WM_KEYDOWN, VK_TAB };
    CHECK(IsDialogMessage(window, &tab) && GetFocus() == button);
    EnableWindow(box, FALSE);
    CHECK(!IsWindowEnabled(box) && GetNextDlgTabItem(window, button, FALSE) == edit);
    UpdateWindow(window);
    pump();
    DestroyWindow(window);
    CHECK(!IsWindow(edit) && !GetFocus());
}

static void test_drawing(void) {
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO info = { { sizeof(BITMAPINFOHEADER), 64, -64, 1, 32, BI_RGB } };
    DWORD *bits = NULL;
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    CHECK(bitmap && bits);
    HGDIOBJ first = SelectObject(dc, bitmap);
    CHECK(first && GetObjectType(bitmap) == OBJ_BITMAP && GetObjectType(dc) == OBJ_MEMDC);
    BITMAP about;
    CHECK(GetObject(bitmap, sizeof about, &about) == sizeof about && about.bmWidth == 64 && about.bmBits == bits);
    PatBlt(dc, 0, 0, 64, 64, WHITENESS);
    CHECK((bits[0] & 0xffffff) == 0xffffff);
    SetPixel(dc, 3, 2, RGB(1, 2, 3));
    CHECK((bits[2 * 64 + 3] & 0xffffff) == 0x010203 && GetPixel(dc, 3, 2) == RGB(1, 2, 3));
    CHECK(GetPixel(dc, 64, 0) == CLR_INVALID && GetPixel(dc, -1, 0) == CLR_INVALID);

    // Rechteck: Rand mit Stift, innen Pinsel, rechts und unten nicht mehr dabei
    HBRUSH brush = CreateSolidBrush(RGB(0, 200, 0));
    HPEN pen = CreatePen(PS_SOLID, 1, RGB(200, 0, 0));
    SelectObject(dc, brush);
    SelectObject(dc, pen);
    Rectangle(dc, 10, 10, 20, 20);
    CHECK(GetPixel(dc, 10, 10) == RGB(200, 0, 0) && GetPixel(dc, 19, 19) == RGB(200, 0, 0));
    CHECK(GetPixel(dc, 11, 11) == RGB(0, 200, 0) && GetPixel(dc, 20, 20) == RGB(255, 255, 255));
    MoveToEx(dc, 30, 30, NULL);
    LineTo(dc, 40, 30);
    CHECK(GetPixel(dc, 30, 30) == RGB(200, 0, 0) && GetPixel(dc, 39, 30) == RGB(200, 0, 0));
    CHECK(GetPixel(dc, 40, 30) == RGB(255, 255, 255)); // Der letzte Punkt fehlt.
    POINT place;
    CHECK(GetCurrentPositionEx(dc, &place) && place.x == 40 && place.y == 30);
    Ellipse(dc, 40, 40, 60, 60);
    CHECK(GetPixel(dc, 50, 50) == RGB(0, 200, 0) && GetPixel(dc, 40, 40) == RGB(255, 255, 255));
    POINT triangle[3] = { { 2, 60 }, { 22, 60 }, { 12, 40 } };
    Polygon(dc, triangle, 3);
    CHECK(GetPixel(dc, 12, 55) == RGB(0, 200, 0) && GetPixel(dc, 3, 42) == RGB(255, 255, 255));

    // Dicke Linie: überall satt, auch an den Enden
    HPEN thick = CreatePen(PS_SOLID, 9, RGB(0, 0, 200));
    HGDIOBJ thin = SelectObject(dc, thick);
    for (int i = 0; i < 8; i++) {
        static const int to[8][2] = { { 50, 30 }, { 50, 50 }, { 30, 50 }, { 10, 50 }, { 10, 30 }, { 10, 10 }, { 30, 10 },
            { 50, 10 } };
        PatBlt(dc, 0, 0, 64, 64, WHITENESS);
        MoveToEx(dc, 30, 30, NULL);
        LineTo(dc, to[i][0], to[i][1]);
        for (int j = -2; j <= 2; j++) {
            CHECK(GetPixel(dc, 30 + j, 30) == RGB(0, 0, 200) && GetPixel(dc, 30, 30 + j) == RGB(0, 0, 200));
            CHECK(GetPixel(dc, to[i][0] + j, to[i][1]) == RGB(0, 0, 200));
            CHECK(GetPixel(dc, to[i][0], to[i][1] + j) == RGB(0, 0, 200));
        }
        CHECK(GetPixel(dc, (30 + to[i][0]) / 2, (30 + to[i][1]) / 2) == RGB(0, 0, 200));
    }
    PatBlt(dc, 0, 0, 64, 64, WHITENESS);
    DeleteObject(SelectObject(dc, thin));

    // Verschieben, Ausschnitt, Sichern
    CHECK(SaveDC(dc) == 1);
    SetViewportOrgEx(dc, 5, 5, NULL);
    IntersectClipRect(dc, 0, 0, 2, 2);
    RECT r = { -100, -100, 100, 100 };
    FillRect(dc, &r, (HBRUSH)GetStockObject(BLACK_BRUSH));
    RECT clip;
    CHECK(GetClipBox(dc, &clip) == SIMPLEREGION && !clip.left && clip.right == 2);
    CHECK(RestoreDC(dc, -1) && GetPixel(dc, 5, 5) == 0 && GetPixel(dc, 6, 6) == 0);
    CHECK(GetPixel(dc, 4, 5) == RGB(255, 255, 255) && GetPixel(dc, 7, 7) == RGB(255, 255, 255));

    // Kopieren, auch mit Verknüpfung, Strecken und überlappend
    CHECK(BitBlt(dc, 25, 5, 4, 4, dc, 5, 5, SRCCOPY));
    CHECK(GetPixel(dc, 26, 6) == 0 && GetPixel(dc, 27, 7) == RGB(255, 255, 255));
    BitBlt(dc, 25, 5, 4, 4, dc, 25, 5, SRCINVERT);
    CHECK(GetPixel(dc, 27, 7) == 0);
    PatBlt(dc, 25, 5, 4, 4, DSTINVERT);
    CHECK(GetPixel(dc, 27, 7) == RGB(255, 255, 255));
    DWORD small[4] = { 0xff0000, 0x00ff00, 0x0000ff, 0xffffff }; // unterste Zeile zuerst
    BITMAPINFO little = { { sizeof(BITMAPINFOHEADER), 2, 2, 1, 32, BI_RGB } };
    CHECK(StretchDIBits(dc, 0, 0, 8, 8, 0, 0, 2, 2, small, &little, DIB_RGB_COLORS, SRCCOPY));
    CHECK(GetPixel(dc, 0, 0) == RGB(0, 0, 255) && GetPixel(dc, 0, 7) == RGB(255, 0, 0));
    CHECK(GetPixel(dc, 7, 7) == RGB(0, 255, 0) && GetPixel(dc, 7, 0) == RGB(255, 255, 255));

    // Text
    SIZE size, wide;
    CHECK(GetTextExtentPoint32(dc, L"i", 1, &size) && GetTextExtentPoint32(dc, L"iW", 2, &wide));
    CHECK(size.cx > 0 && wide.cx > 2 * size.cx && size.cy == wide.cy);
    TEXTMETRIC metric;
    CHECK(GetTextMetrics(dc, &metric) && metric.tmHeight == size.cy && metric.tmAscent > metric.tmDescent);
    PatBlt(dc, 0, 0, 64, 64, WHITENESS);
    SetTextColor(dc, RGB(255, 0, 0));
    SetBkMode(dc, TRANSPARENT);
    TextOut(dc, 2, 2, L"MM", 2);
    int red = 0, outside = 0;
    for (int i = 0; i < 64 * 64; i++) {
        int in = i % 64 >= 1 && i % 64 <= 40 && i / 64 >= 2 && i / 64 < 2 + size.cy;
        if ((bits[i] & 0xffffff) != 0xffffff) in ? red++ : outside++;
    }
    CHECK(red > 30 && !outside);
    RECT box = { 0, 0, 60, 0 };
    int height = DrawText(dc, L"viele Worte in wenig Platz", -1, &box, DT_CALCRECT | DT_WORDBREAK);
    CHECK(height == box.bottom && height >= 2 * size.cy && box.right <= 60);
    LOGFONT font = { .lfHeight = -30, .lfWeight = FW_BOLD, .lfFaceName = L"Consolas" }, got;
    HFONT big = CreateFontIndirect(&font);
    CHECK(GetObject(big, sizeof got, &got) == sizeof got && got.lfHeight == -30 && got.lfWeight == FW_BOLD);
    HGDIOBJ old = SelectObject(dc, big);
    GetTextExtentPoint32(dc, L"i", 1, &size);
    GetTextExtentPoint32(dc, L"W", 1, &wide);
    CHECK(size.cx == wide.cx && size.cy >= 30); // gleich breite Schrift
    SelectObject(dc, old);

    // Bereiche
    HRGN a = CreateRectRgn(0, 0, 10, 10), b = CreateRectRgn(5, 5, 15, 15);
    CHECK(CombineRgn(a, a, b, RGN_DIFF) == COMPLEXREGION && PtInRegion(a, 4, 9) && !PtInRegion(a, 5, 5));
    CHECK(CombineRgn(a, a, b, RGN_AND) == NULLREGION);
    CHECK(DeleteObject(a) && DeleteObject(b) && !DeleteObject(b));

    SelectObject(dc, first);
    CHECK(DeleteObject(brush) && DeleteObject(pen) && DeleteObject(big) && DeleteObject(bitmap) && DeleteDC(dc));
    CHECK(!DeleteDC(dc));
    // Ein altes Handle darf nie das Objekt treffen, das jetzt an seiner Stelle liegt.
    HBRUSH old_brush = CreateSolidBrush(1);
    DeleteObject(old_brush);
    HBRUSH new_brush = CreateSolidBrush(2);
    CHECK(new_brush != old_brush && !DeleteObject(old_brush) && DeleteObject(new_brush));
    // Nichts bleibt liegen: Es gibt höchstens 10.000 Objekte.
    for (int i = 0; i < 30000; i++) {
        HBRUSH one = CreateSolidBrush(i);
        CHECK(one && DeleteObject(one));
    }
}

// ---- Menüs, Listen, Dialoge ----

static HWND host(DWORD style) {
    return CreateWindow(L"Eltern", L"Rahmen", WS_OVERLAPPEDWINDOW | style, 40, 50, 400, 300, NULL, NULL, NULL, NULL);
}
static int menu_text(HMENU menu, int at, const WCHAR *wanted) {
    WCHAR text[60];
    return GetMenuString(menu, at, text, 60, MF_BYPOSITION) == lstrlenW(wanted) && !lstrcmpW(text, wanted);
}
static void test_menus(void) {
    HMENU bar = CreateMenu(), sub = CreatePopupMenu();
    CHECK(bar && sub && IsMenu(bar) && !IsMenu((HMENU)5));
    CHECK(AppendMenu(sub, MF_STRING, 10, L"&Öffnen\tStrg+O") && AppendMenu(sub, MF_SEPARATOR, 0, NULL));
    CHECK(AppendMenuA(sub, MF_STRING | MF_GRAYED, 11, "Schließen") && AppendMenu(bar, MF_POPUP, (UINT_PTR)sub, L"Datei"));
    CHECK(GetMenuItemCount(sub) == 3 && GetSubMenu(bar, 0) == sub && GetMenuItemID(sub, 0) == 10);
    CHECK(GetMenuItemID(bar, 0) == (UINT)-1 && GetMenuItemCount((HMENU)5) == -1);
    CHECK(menu_text(sub, 0, L"&Öffnen\tStrg+O") && menu_text(sub, 2, L"Schließen"));
    CHECK(InsertMenu(bar, 11, MF_BYCOMMAND | MF_STRING, 12, L"Davor") && GetMenuItemID(sub, 2) == 12); // sucht in Untermenüs
    CHECK(CheckMenuItem(bar, 12, MF_CHECKED) == MF_UNCHECKED && GetMenuState(bar, 12, MF_BYCOMMAND) == MF_CHECKED);
    CHECK(EnableMenuItem(bar, 11, MF_ENABLED) == MF_GRAYED && EnableMenuItem(bar, 99, MF_ENABLED) == -1);
    CHECK((GetMenuState(sub, 1, MF_BYPOSITION) & MF_SEPARATOR) && GetMenuState(bar, 0, MF_BYPOSITION) >> 8 == 4);
    CHECK(ModifyMenu(sub, 12, MF_BYCOMMAND | MF_STRING, 13, L"Neu") && menu_text(sub, 2, L"Neu"));
    CHECK(CheckMenuRadioItem(sub, 10, 13, 13, MF_BYCOMMAND) && GetMenuState(sub, 13, MF_BYCOMMAND) & MF_CHECKED);
    WCHAR text[20] = L"";
    MENUITEMINFO info = { .cbSize = sizeof info, .fMask = MIIM_STRING | MIIM_ID | MIIM_FTYPE | MIIM_DATA, .dwTypeData = text,
        .cch = 20 };
    CHECK(GetMenuItemInfo(sub, 2, TRUE, &info) && info.wID == 13 && info.cch == 3 && info.fType == MFT_RADIOCHECK);
    info = (MENUITEMINFO){ .cbSize = sizeof info, .fMask = MIIM_STRING | MIIM_ID | MIIM_DATA, .wID = 14, .dwItemData = 77,
        .dwTypeData = L"Zuletzt" };
    CHECK(InsertMenuItem(sub, 100, TRUE, &info) && GetMenuItemCount(sub) == 5);
    info = (MENUITEMINFO){ .cbSize = sizeof info, .fMask = MIIM_DATA };
    CHECK(GetMenuItemInfo(bar, 14, FALSE, &info) && info.dwItemData == 77);
    CHECK(!AppendMenu(sub, MF_POPUP, (UINT_PTR)bar, L"Kreis")); // Ein Menü kann sich nicht selbst enthalten.
    CHECK(DeleteMenu(sub, 14, MF_BYCOMMAND) && !DeleteMenu(sub, 14, MF_BYCOMMAND));

    // Leiste im Fenster: nimmt Platz weg und gehört nicht zum Inhalt
    HWND window = host(WS_VISIBLE);
    RECT before, after;
    GetClientRect(window, &before);
    CHECK(!GetMenu(window) && SetMenu(window, bar) && GetMenu(window) == bar);
    GetClientRect(window, &after);
    CHECK(before.bottom - after.bottom == GetSystemMetrics(SM_CYMENU) && before.right == after.right);
    RECT outer = { 0, 0, after.right, after.bottom }, item;
    AdjustWindowRect(&outer, WS_OVERLAPPEDWINDOW, TRUE);
    CHECK(outer.right - outer.left == 400 && outer.bottom - outer.top == 300);
    POINT corner = { 0, 0 };
    ClientToScreen(window, &corner);
    CHECK(GetMenuItemRect(window, bar, 0, &item) && item.top < corner.y && item.bottom <= corner.y && item.right > item.left);
    CHECK(SendMessage(window, WM_NCHITTEST, 0, MAKELPARAM(item.left + 3, item.top + 3)) == HTMENU);
    CHECK(SendMessage(window, WM_NCHITTEST, 0, MAKELPARAM(corner.x + 3, corner.y + 3)) == HTCLIENT);

    // Mit Tasten bedienen: Pfeil runter überspringt Trennlinien, Gesperrtes lässt sich nicht wählen.
    EnableMenuItem(sub, 13, MF_GRAYED);
    static const struct { WPARAM keys[6]; int result; } tries[] = {
        { { VK_DOWN, VK_RETURN }, 10 }, { { VK_DOWN, VK_DOWN, VK_RETURN, VK_ESCAPE }, 0 }, { { VK_UP, VK_RETURN }, 11 },
        { { VK_ESCAPE }, 0 }, { { VK_END, VK_DOWN, VK_RETURN }, 10 },
    };
    SetFocus(window);
    for (int i = 0; i < 5; i++) {
        for (int j = 0; tries[i].keys[j]; j++) PostMessage(window, WM_KEYDOWN, tries[i].keys[j], 0);
        CHECK(TrackPopupMenu(sub, TPM_RETURNCMD, 100, 100, 0, window, NULL) == tries[i].result);
        CHECK(!GetCapture());
    }
    // Ohne TPM_RETURNCMD kommt die Wahl als Nachricht.
    pump();
    count_of_commands = 0;
    PostMessage(window, WM_KEYDOWN, VK_DOWN, 0);
    PostMessage(window, WM_KEYDOWN, VK_RETURN, 0);
    CHECK(TrackPopupMenu(sub, 0, 5000, 5000, 0, window, NULL) && !count_of_commands);
    pump();
    CHECK(count_of_commands == 1 && commands[0] == 10);
    // Über die Leiste: Alt allein, runter öffnet, Eingabe wählt.
    PostMessage(window, WM_KEYDOWN, VK_DOWN, 0);
    PostMessage(window, WM_KEYDOWN, VK_RETURN, 0);
    SendMessage(window, WM_SYSCOMMAND, SC_KEYMENU, 0);
    pump();
    CHECK(count_of_commands == 2 && commands[1] == 10);
    CHECK(GetSystemMenu(window, FALSE) && GetMenuState(GetSystemMenu(window, FALSE), SC_CLOSE, MF_BYCOMMAND) == 0);
    SetMenu(window, NULL);
    GetClientRect(window, &after);
    CHECK(before.bottom == after.bottom && IsMenu(bar));
    SetMenu(window, bar);
    DestroyWindow(window);
    CHECK(!IsMenu(bar) && !IsMenu(sub)); // Das Menü geht mit dem Fenster.

    // Aus den Ressourcen, alte und neue Fassung
    HMENU loaded = LoadMenu(GetModuleHandle(NULL), MAKEINTRESOURCE(1));
    CHECK(loaded && GetMenuItemCount(loaded) == 3 && menu_text(loaded, 1, L"&Stift"));
    CHECK(GetMenuState(loaded, 122, MF_BYCOMMAND) & MF_GRAYED && GetMenuItemCount(GetSubMenu(loaded, 0)) == 4);
    CHECK(DestroyMenu(loaded) && !DestroyMenu(loaded));
    loaded = LoadMenu(GetModuleHandle(NULL), MAKEINTRESOURCE(2));
    CHECK(loaded && GetMenuItemCount(loaded) == 3 && GetMenuState(loaded, 501, MF_BYCOMMAND) & MF_CHECKED);
    CHECK(GetMenuItemID(GetSubMenu(loaded, 2), 0) == 503 && GetMenuState(loaded, 503, MF_BYCOMMAND) & MF_GRAYED);
    DestroyMenu(loaded);
    CHECK(!LoadMenu(GetModuleHandle(NULL), L"Gibt es nicht"));

    // Tastenkürzel
    window = host(0);
    ACCEL made[2] = { { FVIRTKEY, VK_F5, 70 }, { 0, 'x', 71 } };
    HACCEL keys = CreateAcceleratorTable(made, 2);
    count_of_commands = 0;
    MSG press = { window, WM_KEYDOWN, VK_F5 }, wrong = { window, WM_KEYDOWN, 'X' }, letter = { window, WM_CHAR, 'x' };
    CHECK(TranslateAccelerator(window, keys, &press) && commands[0] == MAKEWPARAM(70, 1));
    CHECK(!TranslateAccelerator(window, keys, &wrong) && TranslateAccelerator(window, keys, &letter));
    CHECK(count_of_commands == 2 && commands[1] == MAKEWPARAM(71, 1));
    CHECK(DestroyAcceleratorTable(keys) && !DestroyAcceleratorTable(keys));
    keys = LoadAccelerators(GetModuleHandle(NULL), MAKEINTRESOURCE(1));
    CHECK(CopyAcceleratorTable(keys, made, 2) == 2 && made[0].key == 'N' && made[0].cmd == 108);
    CHECK(made[0].fVirt == (FVIRTKEY | FCONTROL) && CopyAcceleratorTable(keys, NULL, 0) == 4);
    DestroyWindow(window);
}

static void test_lists(void) {
    HWND window = host(WS_VISIBLE);
    WCHAR text[60];
    char bytes[60];
    HWND list = CreateWindow(L"LISTBOX", NULL, WS_CHILD | WS_VISIBLE | WS_BORDER | WS_VSCROLL | LBS_NOTIFY | LBS_SORT, 10, 10,
        150, 110, window, (HMENU)20, NULL, NULL);
    #define SEND(message, first, second) ((int)SendMessage(list, message, (WPARAM)(first), (LPARAM)(second)))
    CHECK(SEND(LB_GETCURSEL, 0, 0) == LB_ERR && SEND(LB_GETTEXT, 0, text) == LB_ERR);
    CHECK(SEND(LB_ADDSTRING, 0, L"Mango") == 0 && SEND(LB_ADDSTRING, 0, L"apfel") == 0 && SEND(LB_ADDSTRING, 0, L"Birne") == 1);
    CHECK(SendMessageA(list, LB_ADDSTRING, 0, (LPARAM)"Möhre") == 3 && SEND(LB_GETCOUNT, 0, 0) == 4);
    CHECK(SEND(LB_GETTEXT, 3, text) == 5 && !lstrcmpW(text, L"Möhre") && SEND(LB_GETTEXTLEN, 3, 0) == 5);
    CHECK(SendMessageA(list, LB_GETTEXT, 3, (LPARAM)bytes) == 6 && !strcmp(bytes, "Möhre"));
    CHECK(SEND(LB_FINDSTRING, -1, L"BI") == 1 && SEND(LB_FINDSTRINGEXACT, -1, L"Bi") == LB_ERR);
    CHECK(SEND(LB_SELECTSTRING, -1, L"m") == 2 && SEND(LB_GETCURSEL, 0, 0) == 2);
    CHECK(SEND(LB_SETITEMDATA, 2, 1234) != LB_ERR && SEND(LB_DELETESTRING, 0, 0) == 3);
    CHECK(SEND(LB_GETITEMDATA, 1, 0) == 1234 && SEND(LB_GETCURSEL, 0, 0) == 1 && SEND(LB_DELETESTRING, 9, 0) == LB_ERR);
    // Leiste kommt erst, wenn es zu viele werden.
    RECT narrow, wide;
    GetClientRect(list, &wide);
    for (int i = 0; i < 40; i++) {
        wsprintf(text, L"Zeile %02d %c %ls", i, 'x', L"Ende");
        SEND(LB_INSERTSTRING, -1, text);
    }
    CHECK(!lstrcmpW(text, L"Zeile 39 x Ende"));
    GetClientRect(list, &narrow);
    CHECK(wide.right - narrow.right == GetSystemMetrics(SM_CXVSCROLL));
    SCROLLINFO scroll = { .cbSize = sizeof scroll, .fMask = SIF_ALL };
    CHECK(GetScrollInfo(list, SB_VERT, &scroll) && scroll.nMax == 42 && scroll.nPage == 4 && !scroll.nPos);
    SEND(WM_VSCROLL, SB_PAGEDOWN, 0);
    CHECK(SEND(LB_GETTOPINDEX, 0, 0) == 4 && GetScrollPos(list, SB_VERT) == 4);
    // Klick und Tasten melden sich beim Elternfenster.
    count_of_commands = 0;
    int row = SEND(LB_GETITEMHEIGHT, 0, 0);
    SEND(WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(20, row + row / 2));
    SEND(WM_LBUTTONUP, 0, MAKELPARAM(20, row + row / 2));
    CHECK(SEND(LB_GETCURSEL, 0, 0) == 5 && commands[count_of_commands - 1] == MAKEWPARAM(20, LBN_SELCHANGE) && !GetCapture());
    SEND(WM_KEYDOWN, VK_END, 0);
    CHECK(SEND(LB_GETCURSEL, 0, 0) == 42 && SEND(LB_GETTOPINDEX, 0, 0) == 39);
    SEND(WM_CHAR, 'b', 0);
    CHECK(SEND(LB_GETCURSEL, 0, 0) == 0);
    SEND(LB_RESETCONTENT, 0, 0);
    GetClientRect(list, &narrow);
    CHECK(narrow.right == wide.right && !SEND(LB_GETCOUNT, 0, 0));
    UpdateWindow(window);
    DestroyWindow(list);

    list = CreateWindow(L"LISTBOX", NULL, WS_CHILD | WS_VISIBLE | LBS_EXTENDEDSEL, 10, 10, 150, 110, window, (HMENU)21, NULL, NULL);
    for (int i = 0; i < 6; i++) SEND(LB_ADDSTRING, 0, L"x");
    SEND(WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(9, 5));
    SEND(WM_LBUTTONUP, 0, MAKELPARAM(9, 5));
    SEND(WM_LBUTTONDOWN, MK_LBUTTON | MK_SHIFT, MAKELPARAM(9, 2 * row + 5));
    SEND(WM_LBUTTONUP, 0, MAKELPARAM(9, 2 * row + 5));
    SEND(WM_LBUTTONDOWN, MK_LBUTTON | MK_CONTROL, MAKELPARAM(9, row + 5));
    SEND(WM_LBUTTONUP, 0, MAKELPARAM(9, row + 5));
    int chosen[6];
    CHECK(SEND(LB_GETSELCOUNT, 0, 0) == 2 && SEND(LB_GETSELITEMS, 6, chosen) == 2 && chosen[0] == 0 && chosen[1] == 2);
    DestroyWindow(list);

    // Auswahlfeld: geschlossen nur so hoch wie eine Zeile
    list = CreateWindow(L"COMBOBOX", NULL, WS_CHILD | WS_VISIBLE | WS_VSCROLL | CBS_DROPDOWNLIST, 10, 10, 150, 200, window,
        (HMENU)22, NULL, NULL);
    RECT r;
    GetWindowRect(list, &r);
    CHECK(r.bottom - r.top < 40 && SEND(CB_GETCURSEL, 0, 0) == CB_ERR);
    for (int i = 0; i < 5; i++) {
        wsprintf(text, L"Wahl %d", i);
        CHECK(SEND(CB_ADDSTRING, 0, text) == i);
    }
    CHECK(SEND(CB_SETCURSEL, 3, 0) == 3 && GetWindowText(list, text, 60) == 6 && !lstrcmpW(text, L"Wahl 3"));
    CHECK(SendMessageA(list, CB_GETLBTEXT, 1, (LPARAM)bytes) == 6 && !strcmp(bytes, "Wahl 1"));
    count_of_commands = 0;
    SetFocus(list);
    SEND(WM_KEYDOWN, VK_DOWN, 0);
    CHECK(SEND(CB_GETCURSEL, 0, 0) == 4 && commands[count_of_commands - 1] == MAKEWPARAM(22, CBN_SELCHANGE));
    // Aufklappen, mit der Maus wählen
    count_of_commands = 0;
    SEND(CB_SHOWDROPDOWN, TRUE, 0);
    CHECK(SEND(CB_GETDROPPEDSTATE, 0, 0) && commands[0] == MAKEWPARAM(22, CBN_DROPDOWN));
    pump();
    COMBOBOXINFO about = { .cbSize = sizeof about };
    CHECK(GetComboBoxInfo(list, &about) && IsWindowVisible(about.hwndList) && GetWindowRect(about.hwndList, &r));
    POINT place = { r.left + 20, r.top + row + row / 2 };
    ScreenToClient(list, &place);
    SEND(WM_MOUSEMOVE, 0, MAKELPARAM(place.x, place.y));
    SEND(WM_LBUTTONUP, 0, MAKELPARAM(place.x, place.y));
    CHECK(SEND(CB_GETCURSEL, 0, 0) == 1 && !SEND(CB_GETDROPPEDSTATE, 0, 0) && !GetCapture());
    // Esc nimmt die Wahl zurück.
    SEND(CB_SHOWDROPDOWN, TRUE, 0);
    SEND(WM_KEYDOWN, VK_DOWN, 0);
    SEND(WM_KEYDOWN, VK_ESCAPE, 0);
    CHECK(SEND(CB_GETCURSEL, 0, 0) == 1 && !SEND(CB_GETDROPPEDSTATE, 0, 0) && !IsWindowVisible(about.hwndList));
    DestroyWindow(list);
    CHECK(!IsWindow(about.hwndList));

    // Mit Eingabe: Der gewählte Text steht im Feld und lässt sich ändern.
    list = CreateWindow(L"COMBOBOX", NULL, WS_CHILD | WS_VISIBLE | CBS_DROPDOWN, 10, 10, 150, 200, window, (HMENU)23, NULL, NULL);
    SEND(CB_ADDSTRING, 0, L"Vorschlag");
    SEND(CB_SETCURSEL, 0, 0);
    GetComboBoxInfo(list, &about);
    SetFocus(list);
    CHECK(GetFocus() == about.hwndItem && GetWindowText(list, text, 60) == 9);
    count_of_commands = 0;
    type(about.hwndItem, L"eigen");
    CHECK(GetWindowText(list, text, 60) == 5 && !lstrcmpW(text, L"eigen") && count_of_commands);
    CHECK(commands[count_of_commands - 1] == MAKEWPARAM(23, CBN_EDITCHANGE) || count_of_commands == 8);

    // Bildlaufleisten am Fenster: Bereich, Seite, begrenzte Stelle
    scroll = (SCROLLINFO){ .cbSize = sizeof scroll, .fMask = SIF_ALL, .nMax = 99, .nPage = 10, .nPos = 95 };
    CHECK(SetScrollInfo(window, SB_VERT, &scroll, TRUE) == 90 && GetWindowLong(window, GWL_STYLE) & WS_VSCROLL);
    GetClientRect(window, &narrow);
    ShowScrollBar(window, SB_VERT, FALSE);
    GetClientRect(window, &wide);
    CHECK(wide.right - narrow.right == GetSystemMetrics(SM_CXVSCROLL) && SetScrollPos(window, SB_VERT, 7, TRUE) == 90);
    DestroyWindow(window);
}

static int dialog_steps;
// Passt ein hoher Dialog mit der normalen Schrift nicht auf den Bildschirm, bekommt er eine kleinere.
static void test_tall_dialog(void) {
    RECT work, frame, units = { 0, 0, 4, 8 };
    SystemParametersInfo(SPI_GETWORKAREA, 0, &work, 0);
    int normal = HIWORD(GetDialogBaseUnits());
    struct { DLGTEMPLATE head; WORD menu, class, title; } tall = { { WS_POPUP | WS_CAPTION, 0, 0, 0, 0, 100, 0 } };
    for (int part = 80; part <= 120; part += 20) {
        tall.head.cy = work.bottom * 8 / normal * part / 100;
        HWND dialog = CreateDialogIndirect(NULL, &tall.head, NULL, NULL);
        CHECK(dialog && GetWindowRect(dialog, &frame) && MapDialogRect(dialog, &units));
        CHECK(part == 80 ? units.bottom == normal : units.bottom < normal);
        CHECK(frame.bottom - frame.top <= work.bottom);
        DestroyWindow(dialog);
        SetRect(&units, 0, 0, 4, 8);
    }
}
static INT_PTR CALLBACK answer(HWND dialog, UINT message, WPARAM first, LPARAM second) {
    switch (message) {
    case WM_INITDIALOG:
        CHECK(second == 55 && first == (WPARAM)GetDlgItem(dialog, 301));
        SetDlgItemText(dialog, 301, L"Vorgabe");
        CHECK(SendDlgItemMessage(dialog, 302, CB_ADDSTRING, 0, (LPARAM)L"Eins") == 0);
        CheckRadioButton(dialog, 303, 304, 303);
        PostMessage(dialog, WM_APP, 0, 0);
        return TRUE;
    case WM_APP: {
        // Der Fokus steht im ersten Feld, sein Text ist ausgewählt.
        HWND edit = GetDlgItem(dialog, 301), radio = GetDlgItem(dialog, 303);
        DWORD from, to;
        CHECK(IsWindowVisible(dialog) && GetFocus() == edit && !IsWindowEnabled(GetWindow(dialog, GW_OWNER)));
        SendMessage(edit, EM_GETSEL, (WPARAM)&from, (LPARAM)&to);
        CHECK(from == 0 && to == 7);
        MSG tab = { edit, WM_KEYDOWN, VK_TAB }, down = { radio, WM_KEYDOWN, VK_DOWN }, letter = { radio, WM_CHAR, 'p' };
        CHECK(IsDialogMessage(dialog, &tab) && GetFocus() == GetDlgItem(dialog, 302));
        SetFocus(radio);
        CHECK(IsDialogMessage(dialog, &down) && GetFocus() == GetDlgItem(dialog, 304) && IsDlgButtonChecked(dialog, 304));
        CHECK(IsDialogMessage(dialog, &letter) && GetFocus() == GetDlgItem(dialog, 302)); // "&Papier:" führt zum Feld dahinter
        RECT units = { 0, 0, 4, 8 };
        LONG base = GetDialogBaseUnits();
        CHECK(MapDialogRect(dialog, &units) && units.right == LOWORD(base) && units.bottom == HIWORD(base));
        dialog_steps++;
        SetFocus(edit);
        MSG enter = { edit, WM_KEYDOWN, VK_RETURN };
        CHECK(IsDialogMessage(dialog, &enter)); // drückt den hervorgehobenen Knopf
        return TRUE;
    }
    case WM_APP + 1:
        SetWindowLongPtr(dialog, DWLP_MSGRESULT, 678);
        return TRUE;
    case WM_COMMAND:
        if (LOWORD(first) == IDOK) {
            dialog_steps++;
            CHECK(SendMessage(dialog, WM_APP + 1, 0, 0) == 678 && LOWORD(SendMessage(dialog, DM_GETDEFID, 0, 0)) == IDOK);
            EndDialog(dialog, 0x123456789);
            return TRUE;
        }
    }
    return FALSE;
}
static INT_PTR CALLBACK quiet(HWND dialog, UINT message, WPARAM first, LPARAM second) {
    return message == WM_COMMAND && LOWORD(first) == 9 && (dialog_steps += 10);
}
static void test_dialogs(void) {
    HINSTANCE me = GetModuleHandle(NULL);
    WCHAR text[60];
    char bytes[10];
    CHECK(LoadString(me, 1, text, 60) == 24 && !lstrcmpW(text, L"Hallo aus den Ressourcen"));
    CHECK(LoadString(me, 16, text, 60) == 8 && !lstrcmpW(text, L"sechzehn") && LoadString(me, 15, text, 4) == 3);
    CHECK(!LoadString(me, 17, text, 60) && LoadStringA(me, 15, bytes, 10) == 9 && !strcmp(bytes, "fünfzehn"));
    HRSRC found = FindResource(me, MAKEINTRESOURCE(7), RT_RCDATA);
    CHECK(found && SizeofResource(me, found) == 9 && !strcmp(LockResource(LoadResource(me, found)), "Rohdaten"));
    CHECK(FindResourceA(me, "#7", "#10") == found && !FindResource(me, L"#8", RT_RCDATA));
    CHECK(GetLastError() == ERROR_RESOURCE_NAME_NOT_FOUND || GetLastError() == ERROR_RESOURCE_DATA_NOT_FOUND);

    HWND window = host(WS_VISIBLE);
    SetFocus(window);
    test_tall_dialog();
    CHECK(DialogBoxParam(me, MAKEINTRESOURCE(1), window, answer, 55) == 0x123456789 && dialog_steps == 2);
    CHECK(IsWindowEnabled(window) && DialogBox(me, L"Gibt es nicht", window, answer) == -1);
    HWND dialog = CreateDialog(me, MAKEINTRESOURCE(2), window, quiet);
    CHECK(dialog && GetDlgItem(dialog, 9) && !IsWindowVisible(dialog) && IsWindowEnabled(window));
    SendDlgItemMessage(dialog, 9, BM_CLICK, 0, 0);
    CHECK(dialog_steps == 12);
    DestroyWindow(window); // nimmt mit, was ihm gehört
    CHECK(!IsWindow(dialog));

    // Symbole
    HICON icon = LoadIcon(me, MAKEINTRESOURCE(1));
    ICONINFO about;
    BITMAP size;
    CHECK(icon && LoadIcon(me, MAKEINTRESOURCE(1)) == icon && GetIconInfo(icon, &about) && about.fIcon);
    CHECK(GetObject(about.hbmColor, sizeof size, &size) && size.bmWidth == 32 && size.bmHeight == 32);
    HICON copy = CreateIconIndirect(&about), small = LoadImage(me, MAKEINTRESOURCE(1), IMAGE_ICON, 16, 16, 0);
    CHECK(copy && copy != icon && small && small != icon && LoadIcon(NULL, IDI_ERROR) && !LoadIcon(me, L"Fehlt"));
    // Zu einem neuen Speicher-DC passt nur ein Bild mit zwei Farben, deshalb das vom Bildschirm.
    HDC dc = CreateCompatibleDC(NULL), screen = GetDC(NULL);
    HBITMAP bitmap = CreateCompatibleBitmap(screen, 48, 48);
    ReleaseDC(NULL, screen);
    HGDIOBJ old = SelectObject(dc, bitmap);
    for (int i = 0; i < 3; i++) {
        PatBlt(dc, 0, 0, 48, 48, WHITENESS);
        CHECK(DrawIconEx(dc, 8, 8, i == 0 ? icon : i == 1 ? copy : small, 32, 32, 0, NULL, DI_NORMAL));
        // Außen und in der Ecke durchsichtig, in der Fläche blau
        CHECK(GetPixel(dc, 8, 8) == RGB(255, 255, 255) && GetPixel(dc, 7, 20) == RGB(255, 255, 255));
        CHECK(GetPixel(dc, 20, 12) == RGB(52, 100, 200));
    }
    SelectObject(dc, old);
    CHECK(DeleteObject(bitmap) && DeleteDC(dc) && DeleteObject(about.hbmColor) && DeleteObject(about.hbmMask));
    CHECK(DestroyIcon(copy) && !DestroyIcon(copy));
}

static void test_extras(void) {
    HWND window = host(WS_VISIBLE);
    CHECK(SetProp(window, L"Wert", (HANDLE)77) && GetPropA(window, "Wert") == (HANDLE)77 && !GetProp(window, L"wer"));
    CHECK(RemoveProp(window, L"Wert") == (HANDLE)77 && !GetProp(window, L"Wert"));
    WINDOWPLACEMENT place = { sizeof place };
    ShowWindow(window, SW_MAXIMIZE);
    CHECK(GetWindowPlacement(window, &place) && place.showCmd == SW_MAXIMIZE && place.rcNormalPosition.left == 40);
    ShowWindow(window, SW_RESTORE);

    // Zwischenablage: Text gibt es in beiden Fassungen, Eigenes nur so, wie es hineinkam.
    HGLOBAL block = GlobalAlloc(GMEM_MOVEABLE, 5);
    memcpy(GlobalLock(block), "Grün", 5); // ohne Platz für eine 0
    CHECK(OpenClipboard(window) && EmptyClipboard() && SetClipboardData(CF_TEXT, block) && CloseClipboard());
    CHECK(IsClipboardFormatAvailable(CF_UNICODETEXT) && !IsClipboardFormatAvailable(CF_BITMAP) && !GetClipboardData(CF_TEXT));
    CHECK(OpenClipboard(window) && !lstrcmpW(GetClipboardData(CF_UNICODETEXT), L"Grün") && CloseClipboard());
    CHECK(GetClipboardOwner() == window);
    HWND edit = make(L"EDIT", L"", 0, 6, window);
    WCHAR text[60];
    SendMessage(edit, WM_PASTE, 0, 0);
    GetWindowText(edit, text, 60);
    CHECK(!lstrcmpW(text, L"Grün") && SendMessage(edit, EM_CANUNDO, 0, 0));

    // Rückgängig: Tippen am Stück ist ein Schritt, noch einmal stellt wieder her.
    type(edit, L" und Blau");
    CHECK(SendMessage(edit, EM_UNDO, 0, 0) && GetWindowText(edit, text, 60) == 4);
    SendMessage(edit, WM_UNDO, 0, 0);
    CHECK(GetWindowText(edit, text, 60) == 13 && !lstrcmpW(text, L"Grün und Blau"));
    SetWindowText(edit, L"neu");
    CHECK(!SendMessage(edit, EM_CANUNDO, 0, 0));

    // Auf ein Objekt oder eine Nachricht warten
    HANDLE event = CreateEvent(NULL, FALSE, FALSE, NULL);
    UpdateWindow(window);
    pump();
    CHECK(MsgWaitForMultipleObjects(1, &event, FALSE, 30, QS_ALLINPUT) == WAIT_TIMEOUT);
    SetEvent(event);
    CHECK(MsgWaitForMultipleObjects(1, &event, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0);
    PostMessage(window, WM_USER, 0, 0);
    CHECK(MsgWaitForMultipleObjects(1, &event, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + 1);
    pump();
    HANDLE thread = CreateThread(NULL, 0, other, window, 0, NULL); // schickt eine Nachricht, während wir warten
    CHECK(MsgWaitForMultipleObjects(1, &event, FALSE, INFINITE, QS_ALLINPUT) == WAIT_OBJECT_0 + 1);
    WaitForSingleObject(thread, INFINITE);
    CloseHandle(thread);
    CloseHandle(event);
    DestroyWindow(window);
}

// Eigener Einstieg, damit die alte msvcrt.dll reicht
void start(void) {
    if (!strstr(GetCommandLineA(), "pruefen")) ExitProcess(show());
    test_drawing();
    test_windows();
    test_controls();
    test_menus();
    test_lists();
    test_dialogs();
    test_extras();
    printf("Fenster geprüft\n");
    fflush(stdout);
    ExitProcess(0);
}
