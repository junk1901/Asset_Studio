# 앱이 띄운 Windows 파일 창에 경로를 넣고 확인을 누른다. 화면 검사에서만 쓴다.
# 사용법: pwsh file_dialog.ps1 -ProcessId 1234 -ListFile path.txt
param([int]$ProcessId, [string]$ListFile)
$ErrorActionPreference = 'Stop'
$PSStyle.OutputRendering = 'PlainText'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -Namespace Studio -Name Win -MemberDefinition @'
public delegate bool Each(IntPtr h, IntPtr p);
[DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr p);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Each f, IntPtr p);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int SendMessage(IntPtr h, int m, IntPtr w, System.Text.StringBuilder s);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, string s);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, int m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
static string Class(IntPtr h) { var s = new System.Text.StringBuilder(99); GetClassName(h, s, 99); return s.ToString(); }
public static string Text(IntPtr h) { var s = new System.Text.StringBuilder(2000); SendMessage(h, 0xD, (IntPtr)2000, s); return s.ToString(); }
/// 나중에 뜬 창이 먼저 나온다.
public static IntPtr[] Dialogs(int pid) {
    var found = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((h, p) => { int id; GetWindowThreadProcessId(h, out id); if (id == pid && IsWindowVisible(h) && Class(h) == "#32770") found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
}
public static IntPtr[] Children(IntPtr dialog, string name) {
    var found = new System.Collections.Generic.List<IntPtr>();
    EnumChildWindows(dialog, (h, p) => { if (Class(h) == name && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
}
/// 파일 이름 칸은 ComboBox 안에, 폴더 이름 칸은 창 바로 아래에 있다.
public static IntPtr NameBox(IntPtr dialog) {
    foreach (var h in Children(dialog, "Edit")) {
        var parent = GetParent(h);
        if (parent == dialog || Class(parent) == "ComboBox") return h;
    }
    return IntPtr.Zero;
}
'@
$text = Get-Content $ListFile -Encoding utf8 -TotalCount 1

foreach ($i in 1..75) {
    Start-Sleep -Milliseconds 200
    $dialog = [Studio.Win]::Dialogs($ProcessId) | Select-Object -First 1
    if ($dialog) { $box = [Studio.Win]::NameBox($dialog); if ($box -ne 0) { break } }
}
if (-not $dialog) { throw '파일 창을 찾지 못했습니다' }
Start-Sleep -Milliseconds 500 # 폴더 목록을 읽는 동안에는 입력을 되돌린다.
$null = [Studio.Win]::SendMessage($box, 0xC, 0, $text) # WM_SETTEXT
$null = [Studio.Win]::PostMessage([Studio.Win]::GetDlgItem($dialog, 1), 0xF5, 0, 0) # BM_CLICK
foreach ($i in 1..50) {
    Start-Sleep -Milliseconds 100
    $left = [Studio.Win]::Dialogs($ProcessId)
    if (-not $left) { exit 0 }
}
# 창이 남아 있으면 Windows가 경로를 거부한 것이다. 화면의 글을 이유로 남긴다.
$seen = $left | ForEach-Object { [Studio.Win]::Text($_); [Studio.Win]::Children($_, 'Static') + [Studio.Win]::Children($_, 'Edit') | ForEach-Object { [Studio.Win]::Text($_) } }
[Console]::Error.WriteLine("파일 창이 닫히지 않았습니다: " + (($seen | Where-Object { $_ }) -join ' / '))
exit 1
