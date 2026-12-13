; Simplified Chinese messages for Inno Setup 6 (UTF-8)

[LangOptions]
LanguageName=简体中文
LanguageID=$0804
LanguageCodePage=0
DialogFontName=Microsoft YaHei UI
DialogFontSize=9
WelcomeFontName=Microsoft YaHei UI
WelcomeFontSize=14

[Messages]
SetupAppTitle=安装向导
SetupWindowTitle=安装 - %1
UninstallAppTitle=卸载
UninstallAppFullTitle=卸载 %1

InformationTitle=提示
ConfirmTitle=确认
ErrorTitle=错误

SetupLdrStartupMessage=即将安装 %1，是否继续？
LdrCannotCreateTemp=无法创建临时文件，安装已中止
LdrCannotExecTemp=无法在临时目录中执行文件，安装已中止
HelpTextNote=

LastErrorMessage=%1.%n%n错误 %2：%3
SetupFileMissing=安装目录中缺少文件 %1，请检查安装包或重新获取。
SetupFileCorrupt=安装文件已损坏，请重新获取安装程序。
SetupFileCorruptOrWrongVer=安装文件已损坏或与当前安装版本不兼容。
InvalidParameter=传入了无效的命令行参数：%n%n%1
SetupAlreadyRunning=安装程序已在运行。
WindowsVersionNotSupported=当前 Windows 系统版本不支持该程序。
WindowsServicePackRequired=本程序需要 %1 Service Pack %2 或更高版本。
NotOnThisPlatform=本程序无法在 %1 上运行。
OnlyOnThisPlatform=本程序必须在 %1 上运行。
OnlyOnTheseArchitectures=本程序仅支持以下处理器架构的 Windows 系统：%n%n%1
WinVersionTooLowError=本程序需要 %1 %2 或更高版本。
WinVersionTooHighError=本程序不支持在 %1 %2 或更高版本上安装。
AdminPrivilegesRequired=安装本程序需要管理员权限。
PowerUserPrivilegesRequired=安装本程序需要管理员或 Power Users 权限。
SetupAppRunningError=检测到 %1 正在运行。%n%n请先关闭它，再点击“确定”继续，或点击“取消”退出。
UninstallAppRunningError=检测到 %1 正在运行。%n%n请先关闭它，再点击“确定”继续，或点击“取消”退出。

PrivilegesRequiredOverrideTitle=选择安装模式
PrivilegesRequiredOverrideInstruction=请选择安装范围
PrivilegesRequiredOverrideText1=%1 可以为所有用户安装（需要管理员权限），或仅为当前用户安装。
PrivilegesRequiredOverrideText2=%1 可以仅为当前用户安装，或为所有用户安装（需要管理员权限）。
PrivilegesRequiredOverrideAllUsers=为所有用户安装(&A)
PrivilegesRequiredOverrideAllUsersRecommended=为所有用户安装(&A)（推荐）
PrivilegesRequiredOverrideCurrentUser=仅为我安装(&M)
PrivilegesRequiredOverrideCurrentUserRecommended=仅为我安装(&M)（推荐）

ErrorCreatingDir=无法创建目录 "%1"
ErrorTooManyFilesInDir=无法在目录 "%1" 中创建文件，该目录文件数量过多

ExitSetupTitle=退出安装
ExitSetupMessage=安装尚未完成，如果现在退出将不会安装本程序。%n%n确定要退出安装吗？
AboutSetupMenuItem=关于安装程序(&A)...
AboutSetupTitle=关于安装程序
AboutSetupMessage=%1 版本 %2%n%3%n%n%1 主页：%n%4
AboutSetupNote=
TranslatorNote=

ButtonBack=< 上一步(&B)
ButtonNext=下一步(&N) >
ButtonInstall=立即安装(&I)
ButtonOK=确定
ButtonCancel=取消
ButtonYes=是(&Y)
ButtonYesToAll=全部是(&A)
ButtonNo=否(&N)
ButtonNoToAll=全部否(&O)
ButtonFinish=完成(&F)
ButtonBrowse=浏览(&B)...
ButtonWizardBrowse=浏览(&R)...
ButtonNewFolder=新建文件夹(&M)

SelectLanguageTitle=选择安装语言
SelectLanguageLabel=请选择安装过程中使用的语言：

ClickNext=点击“下一步”继续，或点击“取消”退出安装。
BeveledLabel=LiquidPlayer 液态玻璃播放器
BrowseDialogTitle=选择文件夹
BrowseDialogLabel=请在下方列表中选择文件夹，然后点击“确定”。
NewFolderName=新建文件夹

WelcomeLabel1=欢迎安装 [name]
WelcomeLabel2=即将把 [name/ver] 安装到您的电脑上。%n%n建议先关闭正在运行的播放器实例再继续安装。

WizardPassword=密码
PasswordLabel1=此安装受密码保护。
PasswordLabel3=请输入密码，然后点击“下一步”继续。
PasswordEditLabel=密码(&P)：
IncorrectPassword=密码不正确，请重试。

WizardLicense=许可协议
LicenseLabel=继续之前请阅读以下重要信息。
LicenseLabel3=请阅读以下许可协议，您必须接受这些条款才能继续安装。
LicenseAccepted=我接受协议(&A)
LicenseNotAccepted=我不接受协议(&D)

WizardInfoBefore=重要说明
InfoBeforeLabel=继续之前请阅读以下重要信息。
InfoBeforeClickLabel=准备好继续后，请点击“下一步”。
WizardInfoAfter=完成说明
InfoAfterLabel=请阅读以下重要信息。
InfoAfterClickLabel=准备好继续后，请点击“下一步”。

WizardUserInfo=用户信息
UserInfoDesc=请输入您的信息。
UserInfoName=用户名(&U)：
UserInfoOrg=组织(&O)：
UserInfoSerial=序列号(&S)：
UserInfoNameRequired=必须输入用户名。

WizardSelectDir=选择安装位置
SelectDirDesc=要把 [name] 安装到哪里？
SelectDirLabel3=安装程序会将 [name] 安装到以下文件夹中（免管理员权限）：
SelectDirBrowseLabel=点击“下一步”继续；如需更换位置，请点击“浏览”。
DiskSpaceGBLabel=至少需要 [gb] GB 可用磁盘空间。
DiskSpaceMBLabel=至少需要 [mb] MB 可用磁盘空间。
CannotInstallToNetworkDrive=无法安装到网络驱动器。
CannotInstallToUNCPath=无法安装到 UNC 网络路径。
InvalidPath=请输入包含盘符的完整路径，例如 C:\APP。
InvalidDrive=所选驱动器不存在或不可访问，请重新选择。
DiskSpaceWarningTitle=磁盘空间不足
DiskSpaceWarning=安装至少需要 %1 KB 可用空间，但目标驱动器仅剩 %2 KB。%n%n仍要继续吗？
DirNameTooLong=文件夹名称或路径过长。
InvalidDirName=文件夹名称无效。
BadDirName32=文件夹名称不能包含以下字符：%n%n%1
DirExistsTitle=文件夹已存在
DirExists=文件夹：%n%n%1%n%n已经存在，仍要安装到该文件夹吗？
DirDoesntExistTitle=文件夹不存在
DirDoesntExist=文件夹：%n%n%1%n%n不存在，是否创建？

WizardSelectComponents=选择组件
SelectComponentsDesc=选择要安装的组件
SelectComponentsLabel2=勾选要安装的组件，取消不需要的组件，然后点击“下一步”。
FullInstallation=完整安装
CompactInstallation=精简安装
CustomInstallation=自定义安装
NoUninstallWarningTitle=组件已存在
NoUninstallWarning=以下组件已存在：%n%n%1%n%n仍要继续吗？
ComponentSize1=%1 KB
ComponentSize2=%1 MB
ComponentsDiskSpaceGBLabel=当前选择至少需要 [gb] GB 空间。
ComponentsDiskSpaceMBLabel=当前选择至少需要 [mb] MB 空间。

WizardSelectTasks=选择附加任务
SelectTasksDesc=还要执行哪些附加设置？
SelectTasksLabel2=选择安装 [name] 时一并执行的任务，然后点击“下一步”：

WizardSelectProgramGroup=选择开始菜单文件夹
SelectStartMenuFolderDesc=要在哪里创建快捷方式？
SelectStartMenuFolderLabel3=安装程序将在以下开始菜单文件夹中创建快捷方式：
SelectStartMenuFolderBrowseLabel=点击“下一步”继续，或点击“浏览”更改文件夹。
MustEnterGroupName=必须输入文件夹名称。
GroupNameTooLong=名称或路径过长。
InvalidGroupName=名称无效。
BadGroupName=名称不能包含以下字符：%n%n%1
NoProgramGroupCheck2=不创建开始菜单文件夹(&D)

WizardReady=准备安装
ReadyLabel1=安装程序已准备好在您的电脑上安装 [name]。
ReadyLabel2a=点击“立即安装”开始，或点击“上一步”检查设置。
ReadyLabel2b=点击“立即安装”开始安装。
ReadyMemoUserInfo=用户信息：
ReadyMemoDir=安装目录：
ReadyMemoType=安装类型：
ReadyMemoComponents=已选组件：
ReadyMemoGroup=开始菜单文件夹：
ReadyMemoTasks=附加任务：

DownloadingLabel2=正在下载文件...
ButtonStopDownload=停止下载(&S)
StopDownload=确定要停止下载吗？
ErrorDownloadAborted=下载已中止
ErrorDownloadFailed=下载失败：%1 %2
ErrorDownloadSizeFailed=获取大小失败：%1 %2
ErrorProgress=进度无效：%1 / %2
ErrorFileSize=文件大小不匹配：预期 %1，实际 %2

ExtractingLabel=正在解压文件...
ButtonStopExtraction=停止解压(&S)
StopExtraction=确定要停止解压吗？
ErrorExtractionAborted=解压已中止
ErrorExtractionFailed=解压失败：%1

ArchiveIncorrectPassword=压缩包密码错误
ArchiveIsCorrupted=压缩包已损坏
ArchiveUnsupportedFormat=不支持的压缩包格式

WizardPreparing=正在准备安装
PreparingDesc=正在准备安装 [name]。
PreviousInstallNotCompleted=上一次安装/卸载尚未完成，请重启电脑后重试。
CannotContinue=无法继续安装，请点击“取消”退出。
ApplicationsFound=以下程序正在占用需要更新的文件，建议自动关闭：
ApplicationsFound2=以下程序正在占用需要更新的文件，安装完成后将尝试重启：
CloseApplications=自动关闭这些程序(&A)
DontCloseApplications=不要关闭(&D)
ErrorCloseApplications=无法自动关闭全部程序，请手动关闭后继续。
PrepareToInstallNeedsRestart=需要重启电脑以完成安装，是否立即重启？

WizardInstalling=正在安装
InstallingLabel=请稍候，正在将 [name] 安装到您的电脑上...

FinishedHeadingLabel=[name] 安装完成
FinishedLabelNoIcons=已在您的电脑上安装 [name]。
FinishedLabel=已在您的电脑上安装 [name]，可通过快捷方式或直接双击音视频文件启动。
ClickFinish=点击“完成”退出安装向导。
FinishedRestartLabel=需要重启电脑以完成安装，是否立即重启？
FinishedRestartMessage=需要重启电脑以完成安装，是否立即重启？
ShowReadmeCheck=查看说明文档
YesRadio=立即重启(&Y)
NoRadio=稍后手动重启(&N)
RunEntryExec=立即启动 %1
RunEntryShellExec=查看 %1

ChangeDiskTitle=需要下一张磁盘
SelectDiskLabel2=请插入磁盘 %1 并点击“确定”。
PathLabel=路径(&P)：
FileNotInDir2=在 "%2" 中未找到 "%1"。
SelectDirectoryLabel=请指定下一张磁盘路径。

SetupAborted=安装未完成，请排查问题后重新运行安装程序。
AbortRetryIgnoreSelectAction=选择操作
AbortRetryIgnoreRetry=重试(&T)
AbortRetryIgnoreIgnore=忽略并继续(&I)
AbortRetryIgnoreCancel=取消安装
RetryCancelSelectAction=选择操作
RetryCancelRetry=重试(&T)
RetryCancelCancel=取消

StatusClosingApplications=正在关闭相关程序...
StatusCreateDirs=正在创建目录...
StatusExtractFiles=正在释放程序文件...
StatusDownloadFiles=正在下载文件...
StatusCreateIcons=正在创建快捷方式...
StatusCreateIniEntries=正在写入配置...
StatusCreateRegistryEntries=正在注册文件打开方式...
StatusRegisterFiles=正在注册组件...
StatusSavingUninstall=正在写入卸载信息...
StatusRunProgram=正在完成安装...
StatusRestartingApplications=正在重启程序...
StatusRollback=正在回滚更改...

ErrorInternal2=内部错误：%1
ErrorFunctionFailedNoCode=%1 失败
ErrorFunctionFailed=%1 失败；错误码 %2
ErrorFunctionFailedWithMessage=%1 失败；错误码 %2。%n%3
ErrorExecutingProgram=无法执行文件：%n%1

ErrorRegOpenKey=打开注册表项失败：%n%1\%2
ErrorRegCreateKey=创建注册表项失败：%n%1\%2
ErrorRegWriteKey=写入注册表项失败：%n%1\%2
ErrorIniEntry=写入 INI 文件 "%1" 失败。

FileAbortRetryIgnoreSkipNotRecommended=跳过此文件(&S)
FileAbortRetryIgnoreIgnoreNotRecommended=忽略错误继续(&I)
SourceIsCorrupted=源文件已损坏
SourceDoesntExist=源文件 "%1" 不存在
SourceVerificationFailed=源文件校验失败：%1
VerificationSignatureDoesntExist=签名文件 "%1" 不存在
VerificationSignatureInvalid=签名文件 "%1" 无效
VerificationKeyNotFound=签名文件 "%1" 密钥未知
VerificationFileNameIncorrect=文件名校验失败
VerificationFileTagIncorrect=文件标记校验失败
VerificationFileSizeIncorrect=文件大小校验失败
VerificationFileHashIncorrect=文件哈希校验失败
ExistingFileReadOnly2=目标文件为只读属性，无法替换。
ExistingFileReadOnlyRetry=取消只读并重试(&R)
ExistingFileReadOnlyKeepExisting=保留现有文件(&K)
ErrorReadingExistingDest=读取现有文件出错：
FileExistsSelectAction=选择操作
FileExists2=文件已存在。
FileExistsOverwriteExisting=覆盖现有文件(&O)
FileExistsKeepExisting=保留现有文件(&K)
FileExistsOverwriteOrKeepAll=后续冲突均执行此操作(&D)
ExistingFileNewerSelectAction=选择操作
ExistingFileNewer2=现有文件版本较新。
ExistingFileNewerOverwriteExisting=覆盖(&O)
ExistingFileNewerKeepExisting=保留较新文件(&K)
ExistingFileNewerOverwriteOrKeepAll=后续冲突均执行此操作(&D)
ErrorChangingAttr=修改文件属性失败：
ErrorCreatingTemp=在目标目录创建临时文件失败：
ErrorReadingSource=读取源文件失败：
ErrorCopying=复制文件失败：
ErrorDownloading=下载文件失败：
ErrorExtracting=解压文件失败：
ErrorReplacingExistingFile=替换现有文件失败：
ErrorRestartReplace=RestartReplace 失败：
ErrorRenamingTemp=重命名临时文件失败：
ErrorRegisterServer=无法注册组件：%1
ErrorRegSvr32Failed=RegSvr32 失败，退出码 %1
ErrorRegisterTypeLib=无法注册类型库：%1

UninstallDisplayNameMark=%1 (%2)
UninstallDisplayNameMarks=%1 (%2, %3)
UninstallDisplayNameMark32Bit=32 位
UninstallDisplayNameMark64Bit=64 位
UninstallDisplayNameMarkAllUsers=所有用户
UninstallDisplayNameMarkCurrentUser=当前用户

ErrorOpeningReadme=打开自述文件失败。
ErrorRestartingComputer=无法重启电脑，请手动重启。

UninstallNotFound=找不到文件 "%1"，无法卸载。
UninstallOpenError=无法打开卸载文件 "%1"。
UninstallUnsupportedVer=卸载日志 "%1" 版本不兼容。
UninstallUnknownEntry=卸载日志中遇到未知条目 (%1)。
ConfirmUninstall=确定要彻底卸载 %1 及其组件与文件关联吗？
UninstallOnlyOnWin64=仅支持在 64 位 Windows 上卸载。
OnlyAdminCanUninstall=需要管理员权限才能卸载。
UninstallStatusLabel=正在卸载 %1，请稍候...
UninstalledAll=已成功卸载 %1。
UninstalledMost=%1 卸载完成，部分残留文件可手动删除。
UninstalledAndNeedsRestart=需要重启电脑完成卸载，是否立即重启？
UninstallDataCorrupted="%1" 已损坏，无法卸载。

ConfirmDeleteSharedFileTitle=删除共享文件？
ConfirmDeleteSharedFile2=系统显示已无程序使用此共享文件，是否删除？
SharedFileNameLabel=文件名：
SharedFileLocationLabel=位置：
WizardUninstalling=卸载进度
StatusUninstalling=正在卸载 %1...

ShutdownBlockReasonInstallingApp=正在安装 %1。
ShutdownBlockReasonUninstallingApp=正在卸载 %1。

[CustomMessages]
NameAndVersion=%1 版本 %2
AdditionalIcons=快捷方式选项：
CreateDesktopIcon=创建桌面快捷方式(&D)
CreateQuickLaunchIcon=创建快速启动图标(&Q)
ProgramOnTheWeb=%1 主页
UninstallProgram=卸载 %1
LaunchProgram=启动 %1
AssocFileExtension=关联 %2 音视频文件到 %1(&A)
AssocingFileExtension=正在注册 %2 文件打开方式...
AutoStartProgramGroupDescription=启动：
AutoStartProgram=开机自动启动 %1
AddonHostProgramNotFound=在所选目录中未找到 %1，仍要继续吗？
OpenDefaultApps=打开 Windows 默认应用设置（可手动设为默认播放器）
RegisterFileAssoc=注册系统“打开方式”与默认应用候选（支持 31 种常见/无损音视频）
