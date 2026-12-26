# The description of WinGet

`Microsoft.Management.Deployment.winmd` is a part of the package
[Microsoft.WindowsPackageManager.ComInterop](https://www.nuget.org/packages/Microsoft.WindowsPackageManager.ComInterop) 1.29.380
by Microsoft (MIT licence), unchanged. It is needed twice:

- **When NaRa runs.** It has to lie beside the program. WinGet is a program of its own, and Windows reads here how to hand things over
  between the two. Without it the page with the apps says that they cannot be reached, and the log says why.
- **When the bindings are made.** `windows/src/store/bindings.rs` was generated from it by `windows-bindgen` 0.65.0, with
  `--flat --reference windows,skip-root,Windows` and only the types that NaRa uses. Do not change that file by hand.
