// Adds the home screen widget to the Android project. src-tauri/gen/android is
// not tracked, so CI copies the widget there after `tauri android init`.
const fs = require('fs');
const path = require('path');

const tauri = path.resolve(__dirname, '..', 'src-tauri');
const widget = path.join(tauri, 'widget', 'android');
const main = path.join(tauri, 'gen', 'android', 'app', 'src', 'main');
const manifestFile = path.join(main, 'AndroidManifest.xml');

if (!fs.existsSync(manifestFile)) {
  console.error(
    `android-widget: ${manifestFile} not found, run "tauri android init" first`
  );
  process.exit(1);
}

const code = path.join(main, 'java', 'fr', 'nytuo', 'cosmiccomics');
fs.cpSync(path.join(widget, 'java'), code, { recursive: true });
fs.cpSync(path.join(widget, 'res'), path.join(main, 'res'), {
  recursive: true,
});

let manifest = fs.readFileSync(manifestFile, 'utf8');
if (!manifest.includes('.ContinueWidget')) {
  if (!manifest.includes('</application>')) {
    console.error(`android-widget: no application in ${manifestFile}`);
    process.exit(1);
  }
  const parts = `    <receiver
            android:name=".ContinueWidget"
            android:exported="false"
            android:label="@string/widget_continue">
            <intent-filter>
                <action android:name="android.appwidget.action.APPWIDGET_UPDATE" />
            </intent-filter>
            <meta-data
                android:name="android.appwidget.provider"
                android:resource="@xml/widget_continue_info" />
        </receiver>
        <provider
            android:name=".WidgetStarter"
            android:authorities="\${applicationId}.widget"
            android:exported="false" />
    `;
  manifest = manifest.replace('</application>', `${parts}</application>`);
  fs.writeFileSync(manifestFile, manifest);
}

console.log(`android-widget: added to ${main}`);
