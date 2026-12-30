# Code Signing & Cross-Platform Release Guide

Save Land 3D uses a **zero-cost open-source signing model** for Windows, Linux, and Web (keeping 95% of protocol inflows flowing to real-world reforestation and verified Guardians, with Apple macOS/iOS signing plugged in separately using your Apple Developer account).

## 1. Windows (Priority 1 — DirectX 12)

### Path A: Microsoft Store `.msix` (`$0` — Instant Zero SmartScreen!)
1. Create a free individual Microsoft Partner Center account (ID + selfie verification; no registration fee).
2. Reserve the app name **Save Land 3D** and copy your assigned **Publisher CN** (`CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX`).
3. Set the GitHub repository variable:
   - `RUNE_WINDOWS_PUBLISHER` = `CN=<your-partner-center-guid>`
4. Push a release tag (`git tag v0.1.0 && git push --tags`). GitHub Actions runs `rune bundle --format msix --resource ..\build\save_land_core.dll:save_land_core.dll`.
5. Upload the generated `.msix` to Partner Center. Microsoft Store automatically re-signs the package with Microsoft's globally trusted certificate — Windows users install with **zero SmartScreen warnings**.

### Path B: Direct `.exe` / `.zip` Downloads via SignPath Foundation (`$0` OSS)
1. Publish your public MIT repository and first tagged GitHub Release (`v0.1.0`).
2. Apply for a free open-source certificate at **https://signpath.org** (MIT [LICENSE](../LICENSE) is already included).
3. Once approved, configure these GitHub repository secrets/variables:
   - Secret: `SIGNPATH_API_TOKEN`
   - Variables: `SIGNPATH_ORG_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_POLICY_SLUG`
4. Every tagged release in [release.yml](../.github/workflows/release.yml) will automatically submit Windows binaries to SignPath's HSM pipeline.

## 2. Linux (Priority 2 — Low-Carbon Vulkan)
No paid CA certificate is needed on Linux:
- `rune bundle --format deb --format tar-gz` emits deterministic `.deb` and `.tar.gz` packages plus `<stem>.bundle.json` containing both **SHA-256** and **BLAKE3** digests.
- Every release generates `SHA256SUMS.txt` and **Sigstore GitHub Artifact Attestations** (`actions/attest-build-provenance@v2`).
- Users can cryptographically verify any downloaded artifact back to the exact GitHub commit:
  ```bash
  sha256sum -c SHA256SUMS.txt --ignore-missing
  gh attestation verify save-land-3d*.deb --owner <YOUR_GITHUB_ORG_OR_USER>
  ```

## 3. Web (`wasm32`)
- Served directly over `https://save.land`'s Cloudflare HTTPS TLS certificate — no OS code-signing certificate required.

## 4. Apple macOS / iOS (Handled Separately Later)
When you are ready to ship macOS `.dmg` or iOS builds using your existing Apple Developer account, `rune bundle` natively reads these environment variables (never stored in `rune.toml`):
- `APPLE_SIGN_IDENTITY` (e.g., `Developer ID Application: ...`)
- `APPLE_NOTARY_KEY` (`.p8` App Store Connect API key path)
- `APPLE_NOTARY_KEY_ID`
- `APPLE_NOTARY_ISSUER_ID`

Run on macOS:
```bash
cd rune-app
rune bundle --format dmg --notarize
```
