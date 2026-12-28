// SPDX-License-Identifier: GPL-2.0-or-later
// Verlangt die Bedienelemente nur im Manifest und lädt sie nie selbst, wie das Setup von Firefox. Unter Windows kommt
// comctl32 dann mit dem ersten Fenster, das eine Klasse daraus braucht. Endet mit 0, sonst mit der Nummer der Prüfung.
// Übersetzt mit Visual Studio 2022, für 32 Bit mit /machine:x86:
//
// cl /nologo /O1 /MD /utf-8 /W3 manifest.c /link /Brepro user32.lib /MANIFEST:EMBED "/MANIFESTDEPENDENCY:type='win32'
// name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
#define UNICODE
#include <windows.h>

static HWND make(const WCHAR *name) {
    return CreateWindowEx(0, name, L"", WS_POPUP, 0, 0, 90, 20, NULL, NULL, GetModuleHandle(NULL), NULL);
}
int main(void) {
    WNDCLASSEX class = { sizeof class };
    if (GetModuleHandle(L"comctl32.dll")) return 1;
    if (make(L"GibtEsNicht") || GetLastError() != ERROR_CANNOT_FIND_WND_CLASS) return 2;
    HWND bar = make(L"msctls_progress32");
    if (!bar) return 3;
    if (!GetModuleHandle(L"comctl32.dll")) return 4;
    if (SendMessage(bar, WM_USER + 2, 40, 0) != 0 || SendMessage(bar, WM_USER + 8, 0, 0) != 40) return 5;
    if (!GetClassInfoEx(NULL, L"SysListView32", &class) || !class.lpfnWndProc) return 6;
    if (!DestroyWindow(bar)) return 7;
    return 0;
}
