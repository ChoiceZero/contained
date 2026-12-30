# Privacy

Contained has no accounts, no ads, no analytics and no crash reporting. Its developer receives no data from it.

## What stays on your computer

- Settings, activity history, launch counts and the results of update checks, in Contained's own data folder.
- Details of each app, such as its name, version, arguments and launch count, in a `.contained` folder inside that app's folder.
- Launch counts and activity history are only recorded while statistics are turned on in Settings.

To list what an app stores, Contained reads folder names and file sizes in your app library and in the usual config, data and cache folders. It does not read the contents of those files.

## What Contained connects to

- GitHub, to look up releases of the apps you add from GitHub, and to download them when you install or update.
- The address of any JSON manifest you add, and the download address it names.
- GitHub, to look for a new version of Contained and to load its release notes.

These servers see your IP address and which release is requested, as with any web page. Automatic checks run when Contained starts. You can turn them off in Settings. The check for Contained itself runs at most once a day.

If the environment variable `GITHUB_TOKEN` is set, Contained sends it to GitHub, and to nobody else, to raise the request limit.

## Bug reports

"Report a bug" opens a form on GitHub in your browser. Opening it sends GitHub the version, your operating system and the kind of error, to fill in the form. Nothing is published until you submit it. Published reports are public.

## Export and delete

- Settings can export your settings, app details and history to a file. That file includes launch arguments, so check it before you share it if you put passwords there.
- Settings can clear the history or reset Contained. Your apps stay in the library folder until you delete them.

Apps you launch from Contained follow their own privacy rules.
