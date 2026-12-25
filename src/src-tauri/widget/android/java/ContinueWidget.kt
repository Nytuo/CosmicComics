package fr.nytuo.cosmiccomics

import android.app.Activity
import android.app.Application
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import java.io.File
import org.json.JSONObject

/**
 * The books being read, on the home screen. The app writes what to show in
 * `widget/widget.json`, in its own data.
 */
class ContinueWidget : AppWidgetProvider() {
  override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
    ids.forEach { show(context, manager, it) }
  }

  override fun onAppWidgetOptionsChanged(
    context: Context,
    manager: AppWidgetManager,
    id: Int,
    options: Bundle
  ) = show(context, manager, id)

  companion object {
    private const val ROW_DP = 84
    private const val HEADER_DP = 36

    fun refresh(context: Context) {
      val manager = AppWidgetManager.getInstance(context) ?: return
      manager
        .getAppWidgetIds(ComponentName(context, ContinueWidget::class.java))
        .forEach { show(context, manager, it) }
    }

    private fun opening(context: Context, link: Uri?, request: Int): PendingIntent {
      val intent = Intent(context, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      if (link != null) intent.setAction(Intent.ACTION_VIEW).setData(link)
      val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
      return PendingIntent.getActivity(context, request, intent, flags)
    }

    private fun show(context: Context, manager: AppWidgetManager, id: Int) {
      val folder = File(context.applicationInfo.dataDir, "widget")
      val data = runCatching { JSONObject(File(folder, "widget.json").readText()) }.getOrNull()
      val books = data?.optJSONArray("items")
      val height = manager.getAppWidgetOptions(id)
        .getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, ROW_DP)
      val rows = ((height - HEADER_DP) / ROW_DP).coerceAtLeast(1)

      val widget = RemoteViews(context.packageName, R.layout.widget_continue)
      widget.setOnClickPendingIntent(R.id.widget_root, opening(context, null, 0))
      data?.optString("heading")?.takeIf { it.isNotEmpty() }?.let {
        widget.setTextViewText(R.id.widget_heading, it)
      }
      widget.removeAllViews(R.id.widget_books)
      val shown = minOf(rows, books?.length() ?: 0)
      widget.setViewVisibility(R.id.widget_empty, if (shown == 0) View.VISIBLE else View.GONE)
      data?.optString("empty")?.let { widget.setTextViewText(R.id.widget_empty, it) }

      for (index in 0 until shown) {
        val book = books!!.getJSONObject(index)
        val row = RemoteViews(context.packageName, R.layout.widget_book)
        row.setTextViewText(R.id.widget_title, book.optString("title"))
        row.setTextViewText(R.id.widget_place, book.optString("place"))
        row.setProgressBar(R.id.widget_progress, 100, book.optInt("percent"), false)
        // The app makes the covers small enough for a widget.
        val cover = book.optString("cover")
        if (cover.isNotEmpty()) {
          BitmapFactory.decodeFile(File(folder, cover).path)?.let {
            row.setImageViewBitmap(R.id.widget_cover, it)
          }
        }
        val link = Uri.Builder().scheme("cosmiccomics").authority("read")
          .appendPath(book.optString("id")).build()
        row.setOnClickPendingIntent(R.id.widget_book, opening(context, link, index + 1))
        widget.addView(R.id.widget_books, row)
      }
      manager.updateAppWidget(id, widget)
    }
  }
}

/**
 * Android makes providers before anything else of the app: a place to start
 * watching for the moment the reader leaves it, without changing the activity
 * that Tauri writes.
 */
class WidgetStarter : ContentProvider(), Application.ActivityLifecycleCallbacks {
  override fun onCreate(): Boolean {
    (context?.applicationContext as? Application)?.registerActivityLifecycleCallbacks(this)
    return true
  }

  override fun onActivityStopped(activity: Activity) =
    ContinueWidget.refresh(activity.applicationContext)

  override fun onActivityCreated(activity: Activity, state: Bundle?) {}
  override fun onActivityStarted(activity: Activity) {}
  override fun onActivityResumed(activity: Activity) {}
  override fun onActivityPaused(activity: Activity) {}
  override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
  override fun onActivityDestroyed(activity: Activity) {}

  // It gives nothing to other apps.
  override fun query(
    uri: Uri,
    projection: Array<String>?,
    selection: String?,
    arguments: Array<String>?,
    order: String?
  ): Cursor? = null

  override fun getType(uri: Uri): String? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, selection: String?, arguments: Array<String>?): Int = 0
  override fun update(
    uri: Uri,
    values: ContentValues?,
    selection: String?,
    arguments: Array<String>?
  ): Int = 0
}
