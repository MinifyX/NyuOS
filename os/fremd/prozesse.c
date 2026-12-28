// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft, wie Programme andere starten und Speicher teilen. Es startet dafür sich selbst: Steht `kind` in
// der Befehlszeile, ist es das gestartete Programm. Übersetzt wie steuerung.c.
#define UNICODE
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

#define CHECK(x) do { if (!(x)) { printf("%d: %s (%lu)\n", __LINE__, #x, GetLastError()); fflush(stdout); ExitProcess(1); } } while (0)
#define FAILS(x, error) do { SetLastError(0); CHECK(!(x) && GetLastError() == (error)); } while (0)
#define FOLDER L"C:\\Benutzer\\Nutzer\\Ein Ordner"

static WCHAR self[MAX_PATH], line[600];
static STARTUPINFOW normal = { sizeof normal };

// Startet `text`, wartet und liefert den Endwert.
static DWORD run(const WCHAR *program, const WCHAR *text, BOOL inherit, DWORD flags, void *environment, const WCHAR *folder,
    STARTUPINFOW *startup) {
    PROCESS_INFORMATION made;
    DWORD code = 0;
    if (text) wcscpy(line, text);
    if (!CreateProcessW(program, text ? line : NULL, NULL, NULL, inherit, flags, environment, folder, startup ? startup : &normal, &made))
        return 0xffff0000 | GetLastError();
    CHECK(made.dwProcessId && made.dwThreadId && made.dwProcessId != GetCurrentProcessId());
    CHECK(WaitForSingleObject(made.hProcess, 10000) == 0 && GetExitCodeProcess(made.hProcess, &code));
    CHECK(CloseHandle(made.hProcess) && CloseHandle(made.hThread));
    return code;
}
#define ERROR_OF(n) (0xffff0000 | (n))

static int child(int count, WCHAR **words) {
    WCHAR text[300];
    const WCHAR *what = words[2];
    if (!wcscmp(what, L"worte")) return count == 6 && !wcscmp(words[3], L"a b") && !wcscmp(words[4], L"\"") && !*words[5] ? 11 : 1;
    if (!wcscmp(what, L"umgebung")) return GetEnvironmentVariableW(L"FARBE", text, 300) == 4 && !wcscmp(text, L"grün")
        && !GetEnvironmentVariableW(L"windir", text, 300) ? 12 : 1;
    if (!wcscmp(what, L"erbt")) return GetEnvironmentVariableW(L"VON_MIR", text, 300) == 2 && GetCurrentDirectoryW(300, text)
        && !wcscmp(text, FOLDER) ? 13 : 1;
    if (!wcscmp(what, L"handle")) return SetEvent((HANDLE)(ULONG_PTR)_wtoi(words[3])) ? 14 : 15;
    if (!wcscmp(what, L"ausgabe")) {
        STARTUPINFOW info;
        GetStartupInfoW(&info);
        printf("aus dem Kind %d %d %d\n", (int)(info.dwFlags & 0xff), (int)info.dwX, (int)info.wShowWindow);
        fprintf(stderr, "Fehlertext\n");
        return 16;
    }
    if (!wcscmp(what, L"warten")) Sleep(INFINITE);
    if (!wcscmp(what, L"speicher")) {
        HANDLE mapping = OpenFileMappingW(FILE_MAP_ALL_ACCESS, FALSE, L"Local\\geteilt"), done = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"fertig");
        int *numbers = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        if (!numbers || numbers[0] != 1) return 1;
        numbers[1000] = numbers[1] * 2;
        SetEvent(done);
        while (numbers[0] == 1) Sleep(1);
        return numbers[0];
    }
    return 2;
}

static void test_start(void) {
    WCHAR text[400];
    CreateDirectoryW(FOLDER, NULL);
    CHECK(CopyFileW(self, FOLDER L"\\Mein Programm.exe", FALSE));
    swprintf(text, 400, L"\"%ls\" kind worte \"a b\" \\\" \"\"", self);
    CHECK(run(NULL, text, FALSE, 0, NULL, NULL, NULL) == 11);
    CHECK(run(self, L"egal kind worte \"a b\" \\\" \"\"", FALSE, 0, NULL, NULL, NULL) == 11);
    // Ohne Anführungszeichen, ohne Endung, mit Leerzeichen im Pfad
    CHECK(run(NULL, FOLDER L"\\Mein Programm kind nichts", FALSE, 0, NULL, NULL, NULL) == 2);
    CHECK(run(NULL, L"prozesse kind nichts", FALSE, 0, NULL, NULL, NULL) == 2); // liegt neben uns
    CHECK(run(L"C:\\Programme\\nix.exe", NULL, FALSE, 0, NULL, NULL, NULL) == ERROR_OF(2));
    CHECK(run(NULL, L"\"C:\\Programme\\nix\" a", FALSE, 0, NULL, NULL, NULL) == ERROR_OF(2));
    CHECK(run(L"C:\\Test\\zeilen.txt", NULL, FALSE, 0, NULL, NULL, NULL) == ERROR_OF(193));
    CHECK(run(self, NULL, FALSE, 0, NULL, L"C:\\Fehlt", NULL) == ERROR_OF(267));
    CHECK(run(self, NULL, FALSE, DEBUG_PROCESS, NULL, NULL, NULL) == ERROR_OF(50));

    // Umgebung: eigene in beiden Fassungen, sonst eine Kopie von unserer
    CHECK(run(self, L"x kind umgebung", FALSE, CREATE_UNICODE_ENVIRONMENT, L"A=1\0FARBE=grün\0", NULL, NULL) == 12);
    CHECK(run(self, L"x kind umgebung", FALSE, 0, "FARBE=gr\xc3\xbcn\0Z=\0", NULL, NULL) == 12);
    SetEnvironmentVariableW(L"VON_MIR", L"ja");
    CHECK(run(self, L"x kind erbt", FALSE, 0, NULL, FOLDER, NULL) == 13);

    // Handles: nur mit beidem, dem Merkmal am Handle und dem Wunsch beim Start
    SECURITY_ATTRIBUTES yes = { sizeof yes, NULL, TRUE };
    HANDLE event = CreateEventW(&yes, TRUE, FALSE, NULL), copy;
    DWORD flags = 9;
    CHECK(GetHandleInformation(event, &flags) && flags == HANDLE_FLAG_INHERIT);
    swprintf(text, 400, L"x kind handle %d", (int)(ULONG_PTR)event);
    CHECK(run(self, text, FALSE, 0, NULL, NULL, NULL) == 15 && WaitForSingleObject(event, 0) == WAIT_TIMEOUT);
    CHECK(run(self, text, TRUE, 0, NULL, NULL, NULL) == 14 && WaitForSingleObject(event, 0) == 0);
    CHECK(SetHandleInformation(event, HANDLE_FLAG_INHERIT, 0) && run(self, text, TRUE, 0, NULL, NULL, NULL) == 15);
    CHECK(DuplicateHandle(GetCurrentProcess(), event, GetCurrentProcess(), &copy, 0, TRUE, DUPLICATE_SAME_ACCESS));
    CHECK(GetHandleInformation(copy, &flags) && flags == HANDLE_FLAG_INHERIT && GetHandleInformation(event, &flags) && !flags);
    FAILS(GetHandleInformation((HANDLE)0x7770, &flags), 6);
    CloseHandle(copy);
    CloseHandle(event);

    // Ausgabe in eine Datei
    HANDLE file = CreateFileW(FOLDER L"\\aus.txt", GENERIC_READ | GENERIC_WRITE, 7, &yes, CREATE_ALWAYS, 0, NULL);
    STARTUPINFOW info = { sizeof info };
    info.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW | STARTF_USEPOSITION;
    info.dwX = 77;
    info.wShowWindow = SW_SHOWMINNOACTIVE;
    info.hStdOutput = info.hStdError = file;
    CHECK(run(self, L"x kind ausgabe", TRUE, 0, NULL, NULL, &info) == 16);
    char written[100] = "";
    DWORD done;
    SetFilePointer(file, 0, NULL, FILE_BEGIN);
    CHECK(ReadFile(file, written, 99, &done, NULL) && strstr(written, "aus dem Kind 5 77 7\r\n") && strstr(written, "Fehlertext"));
    // Ist es nicht vererbbar, bekommt das Kind es auch als Ausgabe nicht.
    DWORD size = GetFileSize(file, NULL);
    CHECK(SetHandleInformation(file, HANDLE_FLAG_INHERIT, 0) && run(self, L"x kind ausgabe", TRUE, 0, NULL, NULL, &info) == 16);
    CHECK(GetFileSize(file, NULL) == size);
    CloseHandle(file);

    // Angehalten, danach beendet
    PROCESS_INFORMATION made;
    wcscpy(line, L"x kind nichts");
    CHECK(CreateProcessW(self, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &normal, &made));
    CHECK(WaitForSingleObject(made.hProcess, 30) == WAIT_TIMEOUT && GetExitCodeProcess(made.hProcess, &done) && done == STILL_ACTIVE);
    CHECK(ResumeThread(made.hThread) == 1 && WaitForSingleObject(made.hProcess, 10000) == 0);
    CHECK(GetExitCodeProcess(made.hProcess, &done) && done == 2);
    CloseHandle(made.hProcess);
    CloseHandle(made.hThread);

    SHELLEXECUTEINFOW order = { sizeof order, SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI };
    order.lpFile = FOLDER L"\\Mein Programm.exe";
    order.lpParameters = L"kind nichts";
    CHECK(ShellExecuteExW(&order) && WaitForSingleObject(order.hProcess, 10000) == 0 && GetExitCodeProcess(order.hProcess, &done) && done == 2);
    CloseHandle(order.hProcess);
    order.lpFile = L"C:\\Test\\zeilen.txt";
    FAILS(ShellExecuteExW(&order), 1155);
    order.lpFile = L"C:\\fehlt.exe";
    FAILS(ShellExecuteExW(&order), 2);
    order.lpVerb = L"runas";
    FAILS(ShellExecuteExW(&order), 2);
    CHECK(WinExec("prozesse kind nichts", SW_HIDE) > 31 && WinExec("nixda", SW_HIDE) == 2);
    WCHAR *last;
    CHECK(SearchPathW(NULL, L"ntdll", L".dll", 400, text, &last) && !_wcsicmp(text, L"C:\\Windows\\System32\\ntdll.dll") && !_wcsicmp(last, L"ntdll.dll"));
    FAILS(SearchPathW(L"C:\\Test", L"ntdll.dll", NULL, 400, text, NULL), 2);
}

static void test_memory(void) {
    HANDLE mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 5000, L"geteilt"), again;
    HANDLE done = CreateEventW(NULL, FALSE, FALSE, L"fertig");
    CHECK(mapping && GetLastError() == 0);
    int *numbers = MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, 0);
    CHECK(numbers && !numbers[1000]);
    numbers[0] = 1;
    numbers[1] = 21;
    PROCESS_INFORMATION made;
    wcscpy(line, L"x kind speicher");
    CHECK(CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &normal, &made));
    CHECK(WaitForSingleObject(done, 10000) == 0 && numbers[1000] == 42);
    numbers[0] = 99;
    DWORD code;
    CHECK(WaitForSingleObject(made.hProcess, 10000) == 0 && GetExitCodeProcess(made.hProcess, &code) && code == 99);
    CloseHandle(made.hProcess);
    CloseHandle(made.hThread);

    CHECK((again = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 10, "geteilt")) && GetLastError() == ERROR_ALREADY_EXISTS);
    CloseHandle(again);
    CHECK((again = OpenFileMappingW(FILE_MAP_READ, FALSE, L"geteilt")));
    FAILS(MapViewOfFile(again, FILE_MAP_WRITE, 0, 0, 0), 5);
    int *copy = MapViewOfFile(again, FILE_MAP_COPY, 0, 0, 4096), old;
    CHECK(copy && (copy[0] = 7) && numbers[0] == 99);
    const int *view = MapViewOfFile(again, FILE_MAP_READ, 0, 0, 0);
    DWORD before;
    CHECK(view[1000] == 42);
    FAILS(VirtualProtect((void *)view, 4, PAGE_READWRITE, &before), 87);
    FAILS(VirtualFree((void *)view, 0, MEM_RELEASE), 87);
    MEMORY_BASIC_INFORMATION about;
    CHECK(VirtualQuery(view, &about, sizeof about) && about.Type == MEM_MAPPED && about.Protect == PAGE_READONLY && about.RegionSize == 8192);
    CHECK(UnmapViewOfFile(view) && UnmapViewOfFile(copy) && UnmapViewOfFile(numbers));
    FAILS(UnmapViewOfFile(view), 487);
    CloseHandle(again);
    CloseHandle(mapping);
    FAILS(OpenFileMappingW(FILE_MAP_READ, FALSE, L"geteilt"), 2);
    FAILS(CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0, NULL), 87);

    HANDLE file = CreateFileW(FOLDER L"\\abbild", GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    FAILS(CreateFileMappingW(file, NULL, PAGE_READWRITE, 0, 0, NULL), ERROR_FILE_INVALID);
    CHECK((mapping = CreateFileMappingW(file, NULL, PAGE_READWRITE, 0, 70000, NULL)) && GetFileSize(file, NULL) == 70000);
    char *text = MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 65536, 0);
    strcpy(text + 4000, "hinten");
    char read[10] = "";
    SetFilePointer(file, 65536 + 4000, NULL, FILE_BEGIN);
    CHECK(FlushViewOfFile(text, 0) && ReadFile(file, read, 7, &code, NULL) && !strcmp(read, "hinten"));
    FAILS(MapViewOfFile(mapping, FILE_MAP_READ, 0, 4096, 0), ERROR_MAPPED_ALIGNMENT);
    text[0] = 'x';
    CHECK(UnmapViewOfFile(text) && CloseHandle(mapping) && SetFilePointer(file, 65536, NULL, FILE_BEGIN) == 65536);
    CHECK(ReadFile(file, read, 1, &code, NULL) && read[0] == 'x' && GetFileSize(file, NULL) == 70000);
    CloseHandle(file);
    (void)old;
}

static int all(void) {
    int count;
    WCHAR **words = CommandLineToArgvW(GetCommandLineW(), &count);
    // Ohne Anführungszeichen zerfällt auch der eigene Pfad in Wörter, `kind` steht dann weiter hinten.
    for (int i = 1; i + 1 < count; i++)
        if (!wcscmp(words[i], L"kind")) return child(count - i + 1, words + i - 1);
    CHECK(GetModuleFileNameW(NULL, self, MAX_PATH));
    // Der Kernel drückt Strg+C und prüft, dass beide enden.
    if (count > 1 && !wcscmp(words[1], L"strg-c")) return run(self, L"x kind warten", FALSE, 0, NULL, NULL, NULL);
    test_start();
    test_memory();
    SHFILEOPSTRUCTW order = { NULL, FO_DELETE, FOLDER L"\0", NULL, FOF_NO_UI };
    CHECK(!SHFileOperationW(&order));
    printf("Prozesse geprüft\n");
    return 0;
}

void start(void) {
    ExitProcess(all());
}
