; Makes the installer. build.ps1 package runs it with the version and the folder of the finished files.
#ifndef Version
  #error Run .\build.ps1 package
#endif
[Setup]
AppId={{AEBCA682-C379-477C-A6E2-E92D447CFD9A}
AppName=Quiet Reader
AppVersion={#Version}
AppVerName=Quiet Reader {#Version}
AppPublisher=y-alshafai
AppPublisherURL=https://github.com/y-alshafai/quiet-reader
AppSupportURL=https://github.com/y-alshafai/quiet-reader/issues
AppUpdatesURL=https://github.com/y-alshafai/quiet-reader/releases
VersionInfoVersion={#Version}
; For this user only, so Windows asks for no administrator.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Quiet Reader
DisableProgramGroupPage=yes
DisableDirPage=no
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
MinVersion=10.0.22000
; The program holds this name while it runs, so its file is never replaced under it.
AppMutex=QuietReader
CloseApplications=no
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\QuietReader.exe
UninstallDisplayName=Quiet Reader
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=dist
OutputBaseFilename=Quiet-Reader-{#Version}-Windows11-ARM64-Setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
en.OpenWith=Offer Quiet Reader in the "Open with" menu
fr.OpenWith=Proposer Quiet Reader dans le menu « Ouvrir avec »
ar.OpenWith=إضافة Quiet Reader إلى قائمة «فتح باستخدام»
en.Forget=Do you also want to delete your marks, notes, bookmarks and settings?%n%nChoose No to keep them for a later installation. A memory in a folder that you chose yourself is never deleted.
fr.Forget=Voulez-vous aussi supprimer vos surlignages, notes, signets et réglages ?%n%nChoisissez Non pour les garder en vue d’une nouvelle installation. Une mémoire placée dans un dossier que vous avez choisi n’est jamais supprimée.
ar.Forget=هل تريد أيضًا حذف التظليلات والملاحظات والإشارات المرجعية والإعدادات؟%n%nاختر «لا» للاحتفاظ بها لتثبيت لاحق. لا تُحذف أبدًا الذاكرة الموجودة في مجلد اخترته بنفسك.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "openwith"; Description: "{cm:OpenWith}"

[Files]
Source: "{#Folder}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Quiet Reader"; Filename: "{app}\QuietReader.exe"
Name: "{userdesktop}\Quiet Reader"; Filename: "{app}\QuietReader.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\QuietReader.exe"; Parameters: "--register"; Tasks: openwith; Flags: runhidden
Filename: "{app}\QuietReader.exe"; Description: "{cm:LaunchProgram,Quiet Reader}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\QuietReader.exe"; Parameters: "--unregister"; Flags: runhidden; RunOnceId: "OpenWith"

[Code]
procedure CurUninstallStepChanged(Step: TUninstallStep);
var Data: String;
begin
  Data := ExpandConstant('{userappdata}\Quiet Reader');
  // No is the answer when nobody is asked.
  if (Step = usPostUninstall) and DirExists(Data) and not UninstallSilent then
    if MsgBox(CustomMessage('Forget'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(Data, True, True, True);
end;
