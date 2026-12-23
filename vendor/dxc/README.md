# Optional DXC (DirectX Shader Compiler) side-by-side DLLs

`dxcompiler.dll` + `dxil.dll` (x64) live here **optionally**. They are
not committed to git (see `.gitignore`); `packaging/LiquidPlayer.iss`
includes them with `skipifsourcedoesntexist`, so packaging succeeds
with or without them. When present beside `liquid-player.exe`, wgpu's
DX12 backend uses Dynamic DXC for WGSL->DXIL compilation; when absent
it falls back to Auto/FXC (verified, no crash).

## Pinned source (verified 2026-12-23)

- Release: microsoft/DirectXShaderCompiler **v1.10.2611**
  https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.10.2611/dxc_2026_11_26.zip
- Zip: 32,522,444 bytes, SHA-256
  `c3a3a2ae487b80907671eb2b141749a875fe316f50de228d1bf20eb96374f113`
- `bin/x64/dxcompiler.dll`: 22,462,304 bytes, SHA-256
  `518cca724267f5d89e1ab5610b70cdcb29311ed65bb9f20ce956f451e7245238`
- `bin/x64/dxil.dll`: 2,070,824 bytes, SHA-256
  `5f85c590a2580c261c8969d1667b8ffeb9bd4bb4e983e067ec880ae4e7039b85`
- Authenticode: both **Valid**, signer CN=Microsoft Corporation,
  issuer CN=Microsoft Code Signing PCA 2024.
- Licences from the same zip (`LICENSE-MS.txt`, `LICENSE-LLVM.txt`,
  `LICENCE-MIT.txt`) are kept beside the DLLs and installed to
  `{app}\licenses` by the installer when present.

Total uncompressed DLL size ~23.4 MiB; installer compression applies.
