# Windows MSIX preview

Build from the repository root in Windows PowerShell with an x64 Rust toolchain and the Windows SDK.

    .\packaging\windows\msix.ps1

The unsigned preview in `dist` uses the local identity `Skylight.LocalPreview`. Keep it out of public releases and Partner Center. Installing it locally requires separate signing with a certificate trusted by the test computer.

For a Store build, copy the three identity values from the MSIX product in Partner Center. Use the reserved name for the display name.

    .\packaging\windows\msix.ps1 -IdentityName '<Package/Identity/Name>' -Publisher '<Package/Identity/Publisher>' -PublisherDisplayName '<Package/Properties/PublisherDisplayName>' -DisplayName 'Skylight'

The package is built with the feature `store`, which leaves out the themes whose pictures and names belong to others. Whoever comes from one of them gets the first theme. Test it with `cargo test -p skylight --features store`.

The app shows its Cargo version. The package adds one to the major version and reserves the last field for the Store, so app 0.8.10 maps to package 1.8.10.0. Keep this mapping consistent when updating.

## Checks on a test account

- Quit any other Skylight copy before opening this one. The two builds share the single-instance lock.
- Open General settings. Check that the version opens Microsoft Store and that startup appears under Windows Startup Apps. Startup is off by default.
- Open the plugins folder from Settings. Settings and plugins live under the package's LocalState folder. Back up anything you want to keep before uninstalling.
- Check the sky.exe and skylight-hook.exe execution aliases. Use a test account for connected tools. Disconnect them in Skylight before uninstalling so their settings no longer reference the hook.
- On first start Windows may ask about notifications, and about capture without a border once glass is on. Check both answers: without the second one there is no glass.
- Settings of a copy installed with the setup are copied on the first start. Check that both copies keep their own afterwards.
- Check notification permission, media controls, glass effects and Bluetooth on a real desktop before submitting.

See [package version rules](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/app-package-requirements) and [startup tasks](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.startuptask).
