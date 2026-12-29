# Runs cargo with the ARM64 LLVM tools.
#   .\build.ps1 test              runs the tests
#   .\build.ps1 build --release   builds the program
#   .\build.ps1 package           builds it and writes the portable copy and the installer to dist
$llvm = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\MartinStorsjo.LLVM-MinGW*\*\bin" -Directory | Select-Object -Last 1
if (-not $llvm) { throw 'Missing C tools. Run: winget install MartinStorsjo.LLVM-MinGW.UCRT' }
# MuPDF is built with make (the copy in LLVM-MinGW has another name) and a Unix shell; its bindings need libclang.
$tools = "$env:USERPROFILE\.cargo\quiet-reader-tools"
if (-not (Test-Path "$tools\make.exe") -or -not (Test-Path "$tools\clang\native\libclang.dll")) { throw 'Missing build tools. See BUILDING.md' }
$env:LIBCLANG_PATH = "$tools\clang\native"
$env:PATH = "$tools;$($llvm.FullName);$env:ProgramFiles\Git\usr\bin;$env:USERPROFILE\.cargo\bin;$env:PATH"
# libclang does not know Rust's name for this target.
$env:BINDGEN_EXTRA_CLANG_ARGS = "--target=aarch64-w64-mingw32 -resource-dir=$((Get-ChildItem (Join-Path $llvm.Parent.FullName 'lib\clang') -Directory | Select-Object -Last 1).FullName.Replace('\','/'))"
$env:CC_aarch64_pc_windows_gnullvm = 'aarch64-w64-mingw32-clang'
$env:CXX_aarch64_pc_windows_gnullvm = 'aarch64-w64-mingw32-clang++'
$env:AR_aarch64_pc_windows_gnullvm = 'llvm-ar'
# Build output stays out of the project folder, which may be synced.
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = "$env:USERPROFILE\.cargo\target-quiet-reader" }
$package = $args[0] -eq 'package'
# The installer is made with Inno Setup 6. Set INNO_SETUP to its folder when it is somewhere else.
$inno = $env:INNO_SETUP, "$PSScriptRoot\..\..\Tools\inno-setup", "$env:LOCALAPPDATA\Programs\Inno Setup 6", "${env:ProgramFiles(x86)}\Inno Setup 6" | Where-Object { $_ } | ForEach-Object { "$_\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($package -and -not $inno) { throw 'Missing Inno Setup 6. Run: winget install JRSoftware.InnoSetup' }
Push-Location $PSScriptRoot
try {
    if ($package) {
        # No personal folder names inside the program.
        $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo", "--remap-path-prefix=$PSScriptRoot=quiet-reader") -join [char]0x1f
        cargo build --release --locked
    } else { cargo @args }
    if ($LASTEXITCODE -or -not $package) { exit $LASTEXITCODE }
    $version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
    $name = "Quiet-Reader-$version-Windows11-ARM64-Portable"
    New-Item -ItemType Directory -Force dist | Out-Null
    $folder = Join-Path $env:CARGO_TARGET_DIR $name
    # Only what is copied below goes into the downloads.
    if (Test-Path $folder) { Remove-Item $folder -Recurse }
    New-Item -ItemType Directory $folder | Out-Null
    Copy-Item "$env:CARGO_TARGET_DIR\release\quiet-reader.exe" "$folder\QuietReader.exe"
    Copy-Item About.txt, LICENSE, ThirdPartyNotices.txt $folder
    Compress-Archive "$folder\*" "dist\$name.zip" -Force
    & $inno /Qp "/DVersion=$version" "/DFolder=$folder" installer.iss
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $files = Get-Item "dist\$name.zip", "dist\Quiet-Reader-$version-Windows11-ARM64-Setup.exe"
    $files | ForEach-Object { "$((Get-FileHash $_ -Algorithm SHA256).Hash.ToLower())  $($_.Name)" } | Set-Content "dist\Quiet-Reader-$version-SHA256.txt" -Encoding ascii
    $files | Select-Object Name, Length
} finally { Pop-Location }
