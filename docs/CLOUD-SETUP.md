# Search your cloud drives

Search Everything can list the **names, sizes and dates** of your files in Google Drive, OneDrive and Dropbox and search them together with your PC. It is **read-only** and **never downloads file contents**.

You do not have to do anything for **Google Drive for desktop** (the `G:` drive): it is searched like a normal drive. The steps below are for *online-only and shared* files and for OneDrive and Dropbox accounts.

## How it works and why you need your own client ID

Each cloud service wants every app to be registered. Instead of shipping one shared key (which would be revoked or abused), you create a free personal "client ID" once for each service and paste it into *Options → Cloud drives*. The sign-in then happens in your browser with the service's own login page. Search Everything never sees your password. The refresh token is stored encrypted with Windows DPAPI in `%APPDATA%\EverythingRust\`.

> Status: the sign-in and sync code is tested against test endpoints but not yet against every kind of real account. Please report problems. One account per service for now.

## Google Drive

1. Open the [Google Cloud Console](https://console.cloud.google.com/apis/credentials) and create a project (any name).
2. *APIs & Services → Library* → search **Google Drive API** → **Enable**.
3. *APIs & Services → OAuth consent screen*: choose **External**, fill in an app name and your e-mail, add yourself under **Test users**. Add the scope `…/auth/drive.metadata.readonly` (read-only file names). Tip: later click **Publish app**, otherwise Google signs you out every 7 days.
4. *Credentials → Create credentials → OAuth client ID → Application type: Desktop app.*
5. In Search Everything: *Options → Cloud drives → Google Drive*, paste the **Client ID** and **Client secret**, press **Save**, then **Sign in** and choose your account in the browser.

## OneDrive

1. Open the [Azure portal → Microsoft Entra ID → App registrations](https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade) → **New registration**.
2. Supported account types: *Accounts in any organizational directory and personal Microsoft accounts*.
3. Redirect URI: platform **Mobile and desktop applications** (public client), value `http://localhost`.
4. *Authentication → Allow public client flows = Yes.* *API permissions → Add → Microsoft Graph → Delegated → `Files.Read.All`.*
5. Copy the **Application (client) ID** into *Options → Cloud drives → OneDrive*, press **Save**, then **Sign in**.

University and work accounts may need an administrator to approve the permission.

## Dropbox

1. Open the [Dropbox App Console](https://www.dropbox.com/developers/apps) → **Create app → Scoped access → Full Dropbox**, any name.
2. *Permissions* tab: tick `files.metadata.read` and press **Submit**.
3. *Settings → OAuth 2 → Redirect URIs*: add `http://localhost:53682` and press **Add**.
4. Copy the **App key** into *Options → Cloud drives → Dropbox*, press **Save**, then **Sign in**.

## Using it

After signing in the index of that service is fetched in the background (a few seconds to a few minutes for large drives) and refreshed on a timer. Cloud results carry a small badge (G, O or D). Use the **Cloud drives** filter chip, or `cloud:` and `src:google` in the search box. Open a cloud result to open it in your browser.

## Remove access

*Options → Cloud drives → Sign out*, and revoke the app in your Google, Microsoft or Dropbox account security settings.
