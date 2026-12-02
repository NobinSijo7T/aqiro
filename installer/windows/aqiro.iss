; AQIRO Windows Installer Script (Inno Setup 6+)
; Produces: AQIRO-Setup-<version>-x64.exe
; Version is derived from Cargo.toml (or passed via /DAppVersion=x.y.z).

#ifndef AppVersion
  #define CargoFile FileOpen("..\..\Cargo.toml")
  #define CargoLine ""
  #define AppVersion ""
  #define InWorkspacePkg 0
  #sub ReadCargoVersion
    #define CargoLine Trim(FileRead(CargoFile))
    #if Pos("[workspace.package]", CargoLine) == 1
      #define InWorkspacePkg 1
    #elif Copy(CargoLine, 1, 1) == "["
      #define InWorkspacePkg 0
    #elif InWorkspacePkg && Pos("version", CargoLine) == 1
      #define Quote1 Pos('"', CargoLine)
      #if Quote1 > 0
        #define Rest Copy(CargoLine, Quote1 + 1)
        #define Quote2 Pos('"', Rest)
        #if Quote2 > 1
          #define AppVersion Copy(Rest, 1, Quote2 - 1)
        #endif
      #endif
    #endif
  #endsub
  #for {0; !FileEof(CargoFile) && AppVersion == ""; 0} ReadCargoVersion
  #expr FileClose(CargoFile)
  #if AppVersion == ""
    #error "Could not determine AppVersion from ..\..\Cargo.toml"
  #endif
#endif

#ifndef StageDir
  #define StageDir "..\..\dist\windows-stage"
#endif

#define DashPos Pos("-", AppVersion)
#if DashPos > 0
  #define NumericBase Copy(AppVersion, 1, DashPos - 1)
#else
  #define NumericBase AppVersion
#endif

#define AppName "AQIRO"
#define AppPublisher "AQIRO"
#define AppDescription "Universal Desktop Search Launcher"
#define AppURL "https://github.com/NobinSijo7T/aqiro"
#define AppExeName "AQIRO.exe"
#define AppIconName "AQIRO.ico"
#define AppUserModelId "AQIRO.DesktopLauncher"

[Setup]
AppId={{8F5E3B4A-2D9C-4E7A-9B11-6A3F4C8E2109}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}/releases
AppComments={#AppDescription}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
AllowNoIcons=yes
UsePreviousAppDir=yes
UsePreviousGroup=yes
UsePreviousTasks=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=AQIRO-Setup-{#AppVersion}-x64
SetupIconFile=..\..\assets\logo\logo.ico
UninstallDisplayIcon={app}\{#AppIconName}
UninstallDisplayName={#AppName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
WizardResizable=no
#ifdef WizardImage
WizardImageFile={#WizardImage}
#endif
#ifdef WizardSmallImage
WizardSmallImageFile={#WizardSmallImage}
#endif
InfoBeforeFile=..\..\README.md
CloseApplications=yes
CloseApplicationsFilter=*.exe,*.dll
RestartApplications=no
VersionInfoVersion={#NumericBase}.0
VersionInfoCompany={#AppPublisher}
VersionInfoDescription={#AppDescription}
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}
VersionInfoTextVersion={#AppVersion}
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
WelcomeLabel1=Welcome to the {#AppName} Setup Wizard
WelcomeLabel2=This will install {#AppName} {#AppVersion} ({#AppDescription}) on your computer.%n%nYour settings, search indexes, and preferences are stored safely per user in %LOCALAPPDATA%\AQIRO.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\{#AppIconName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\assets\*"; DestDir: "{app}\assets"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#AppIconName}"; Comment: "{#AppDescription}"; AppUserModelID: "{#AppUserModelId}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\{#AppIconName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#AppIconName}"; Comment: "{#AppDescription}"; AppUserModelID: "{#AppUserModelId}"; Tasks: desktopicon

[Registry]
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExeName}"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallDelete]
Type: filesandordirs; Name: "{app}\assets"
Type: files; Name: "{app}\{#AppExeName}"
Type: files; Name: "{app}\{#AppIconName}"
Type: files; Name: "{app}\README.md"
Type: dirifempty; Name: "{app}"

[Code]
const
  WM_CLOSE = $0010;
  AQ_MUTEX_NAME = 'Local\AqiroRunningMutex';
  { Inno/Delphi TColor is $00BBGGRR }
  COLOR_WARM_IVORY = $00F3F9FB;   { #fbf9f3 }
  COLOR_DEEP_BROWN = $001A243B;   { #3b241a }
  COLOR_TERRACOTTA = $002A47B8;   { #b8472a }

var
  RemoveUserDataOnUninstall: Boolean;

procedure InitializeWizard();
begin
  { Polished warm ivory / deep brown / muted terracotta identity }
  WizardForm.Color := COLOR_WARM_IVORY;
  WizardForm.MainPanel.Color := COLOR_WARM_IVORY;
  WizardForm.WelcomePage.Color := COLOR_WARM_IVORY;
  WizardForm.InnerPage.Color := COLOR_WARM_IVORY;
  WizardForm.FinishedPage.Color := COLOR_WARM_IVORY;
  WizardForm.WelcomeLabel1.Font.Color := COLOR_DEEP_BROWN;
  WizardForm.WelcomeLabel2.Font.Color := COLOR_DEEP_BROWN;
  WizardForm.PageNameLabel.Font.Color := COLOR_DEEP_BROWN;
  WizardForm.PageDescriptionLabel.Font.Color := COLOR_TERRACOTTA;
  WizardForm.FinishedHeadingLabel.Font.Color := COLOR_DEEP_BROWN;
  WizardForm.FinishedLabel.Font.Color := COLOR_DEEP_BROWN;
end;

function StopRunningAqiroGracefully(const ExePath: String): Boolean;
var
  ResultCode: Integer;
  Wnd: HWND;
  Attempts: Integer;
begin
  Result := True;
  if not CheckForMutexes(AQ_MUTEX_NAME) then
    Exit;

  if (ExePath <> '') and FileExists(ExePath) then
    Exec(ExePath, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);

  Wnd := FindWindowByWindowName('AQIRO');
  if Wnd <> 0 then
    PostMessage(Wnd, WM_CLOSE, 0, 0);

  for Attempts := 1 to 35 do
  begin
    if not CheckForMutexes(AQ_MUTEX_NAME) then
      Exit;
    Sleep(150);
  end;

  Result := not CheckForMutexes(AQ_MUTEX_NAME);
end;

function FindInstalledExePath(): String;
var
  PrevDir: String;
begin
  Result := '';
  if RegQueryStringValue(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F5E3B4A-2D9C-4E7A-9B11-6A3F4C8E2109}_is1', 'InstallLocation', PrevDir) then
  begin
    if FileExists(AddBackslash(PrevDir) + '{#AppExeName}') then
    begin
      Result := AddBackslash(PrevDir) + '{#AppExeName}';
      Exit;
    end;
  end;
  if FileExists(ExpandConstant('{app}\{#AppExeName}')) then
    Result := ExpandConstant('{app}\{#AppExeName}');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExePath: String;
begin
  Result := '';
  ExePath := FindInstalledExePath();
  if not StopRunningAqiroGracefully(ExePath) then
  begin
    Result := 'AQIRO is currently running and could not be closed automatically. Please quit AQIRO from the system tray and retry.';
  end;
end;

function PromptRemoveUserDataDialog(): Boolean;
var
  Form: TSetupForm;
  TitleLabel: TNewStaticText;
  PathLabel: TNewStaticText;
  ScopeLabel: TNewStaticText;
  DataCheck: TNewCheckBox;
  CancelBtn: TNewButton;
  UninstallBtn: TNewButton;
  LocalDataDir: String;
begin
  Result := False;
  RemoveUserDataOnUninstall := False;
  LocalDataDir := ExpandConstant('{localappdata}\AQIRO');

  Form := CreateCustomForm();
  try
    Form.ClientWidth := ScaleX(460);
    Form.ClientHeight := ScaleY(215);
    Form.Caption := 'Uninstall AQIRO';
    Form.Color := COLOR_WARM_IVORY;
    Form.CenterInsideControl(UninstallProgressForm, False);

    TitleLabel := TNewStaticText.Create(Form);
    TitleLabel.Parent := Form;
    TitleLabel.Left := ScaleX(20);
    TitleLabel.Top := ScaleY(18);
    TitleLabel.Width := ScaleX(420);
    TitleLabel.WordWrap := True;
    TitleLabel.Font.Color := COLOR_DEEP_BROWN;
    TitleLabel.Font.Style := [fsBold];
    TitleLabel.Caption := 'Choose what to do with your AQIRO user data';

    DataCheck := TNewCheckBox.Create(Form);
    DataCheck.Parent := Form;
    DataCheck.Left := ScaleX(20);
    DataCheck.Top := ScaleY(52);
    DataCheck.Width := ScaleX(420);
    DataCheck.Checked := False;
    DataCheck.Font.Color := COLOR_DEEP_BROWN;
    DataCheck.Caption := 'Also remove my AQIRO settings, search indexes and local data.';

    PathLabel := TNewStaticText.Create(Form);
    PathLabel.Parent := Form;
    PathLabel.Left := ScaleX(38);
    PathLabel.Top := ScaleY(82);
    PathLabel.Width := ScaleX(402);
    PathLabel.WordWrap := True;
    PathLabel.Font.Color := COLOR_TERRACOTTA;
    PathLabel.Caption := 'Folder affected when checked: ' + LocalDataDir + ' (config, database, index, cache, logs).';

    ScopeLabel := TNewStaticText.Create(Form);
    ScopeLabel.Parent := Form;
    ScopeLabel.Left := ScaleX(38);
    ScopeLabel.Top := ScaleY(122);
    ScopeLabel.Width := ScaleX(402);
    ScopeLabel.WordWrap := True;
    ScopeLabel.Font.Color := COLOR_DEEP_BROWN;
    ScopeLabel.Caption := 'Leave unchecked to keep your configuration and search indexes for future installations. Unrelated user files are never modified.';

    CancelBtn := TNewButton.Create(Form);
    CancelBtn.Parent := Form;
    CancelBtn.Width := ScaleX(90);
    CancelBtn.Height := ScaleY(26);
    CancelBtn.Left := Form.ClientWidth - ScaleX(200);
    CancelBtn.Top := Form.ClientHeight - ScaleY(40);
    CancelBtn.Caption := 'Cancel';
    CancelBtn.ModalResult := mrCancel;
    CancelBtn.Cancel := True;

    UninstallBtn := TNewButton.Create(Form);
    UninstallBtn.Parent := Form;
    UninstallBtn.Width := ScaleX(90);
    UninstallBtn.Height := ScaleY(26);
    UninstallBtn.Left := Form.ClientWidth - ScaleX(102);
    UninstallBtn.Top := Form.ClientHeight - ScaleY(40);
    UninstallBtn.Caption := 'Uninstall';
    UninstallBtn.ModalResult := mrOk;
    UninstallBtn.Default := True;

    if Form.ShowModal() = mrOk then
    begin
      RemoveUserDataOnUninstall := DataCheck.Checked;
      Result := True;
    end;
  finally
    Form.Free();
  end;
end;

function InitializeUninstall(): Boolean;
var
  ExePath: String;
begin
  Result := True;
  RemoveUserDataOnUninstall := False;
  ExePath := ExpandConstant('{app}\{#AppExeName}');
  if not StopRunningAqiroGracefully(ExePath) then
  begin
    if not UninstallSilent() then
      MsgBox('AQIRO is currently running and could not be closed automatically. Please quit AQIRO from the system tray and retry.', mbError, MB_OK);
    Result := False;
    Exit;
  end;

  if not UninstallSilent() then
    Result := PromptRemoveUserDataDialog();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  LocalDataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    { Remove AQIRO startup entry without affecting any other application }
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'AQIRO');

    if RemoveUserDataOnUninstall then
    begin
      LocalDataDir := ExpandConstant('{localappdata}\AQIRO');
      if (LocalDataDir <> '') and (Pos('\AQIRO', LocalDataDir) > 0) and DirExists(LocalDataDir) then
        DelTree(LocalDataDir, True, True, True);
    end;
  end;
end;
