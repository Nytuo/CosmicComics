import SwiftUI
import WidgetKit

struct Book: Decodable, Identifiable {
  let id: String
  let title: String
  let place: String
  let percent: Int
  let cover: String

  var link: URL? {
    let safe = id.addingPercentEncoding(withAllowedCharacters: .alphanumerics)
    return safe.flatMap { URL(string: "cosmiccomics://read/\($0)") }
  }

  var image: UIImage? {
    guard !cover.isEmpty, let folder = Shelf.folder else { return nil }
    return UIImage(contentsOfFile: folder.appendingPathComponent(cover).path)
  }
}

/// What the app wrote for the widget.
struct Shelf: Decodable {
  let heading: String
  let empty: String
  let items: [Book]

  static var folder: URL? {
    FileManager.default
      .containerURL(forSecurityApplicationGroupIdentifier: "group.fr.nytuo.cosmiccomics")?
      .appendingPathComponent("widget")
  }

  static func read() -> Shelf {
    let file = folder?.appendingPathComponent("widget.json")
    let data = file.flatMap { try? Data(contentsOf: $0) }
    let shelf = data.flatMap { try? JSONDecoder().decode(Shelf.self, from: $0) }
    return shelf ?? Shelf(heading: "", empty: "Cosmic Comics", items: [])
  }
}

struct ShelfEntry: TimelineEntry {
  let date: Date
  let shelf: Shelf
}

/// The app asks for a new timeline when it is left: nothing changes until then.
struct ShelfProvider: TimelineProvider {
  func placeholder(in context: Context) -> ShelfEntry {
    let book = Book(id: "", title: "Cosmic Comics", place: "", percent: 40, cover: "")
    return ShelfEntry(date: Date(), shelf: Shelf(heading: "", empty: "", items: [book]))
  }

  func getSnapshot(in context: Context, completion: @escaping (ShelfEntry) -> Void) {
    completion(ShelfEntry(date: Date(), shelf: Shelf.read()))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<ShelfEntry>) -> Void) {
    let entry = ShelfEntry(date: Date(), shelf: Shelf.read())
    completion(Timeline(entries: [entry], policy: .never))
  }
}

private let accent = Color(red: 0.31, green: 0.36, blue: 1)

struct Cover: View {
  let book: Book

  var body: some View {
    if let image = book.image {
      Image(uiImage: image).resizable().scaledToFill()
    } else {
      Color.white.opacity(0.12)
    }
  }
}

struct ProgressLine: View {
  let percent: Int

  var body: some View {
    GeometryReader { place in
      Capsule().fill(.white.opacity(0.25))
      Capsule().fill(accent)
        .frame(width: place.size.width * CGFloat(min(max(percent, 0), 100)) / 100)
    }
    .frame(height: 4)
    .accessibilityHidden(true)
  }
}

struct BookRow: View {
  let book: Book

  var body: some View {
    HStack(spacing: 12) {
      Cover(book: book)
        .frame(width: 44, height: 62)
        .clipShape(RoundedRectangle(cornerRadius: 6))
      VStack(alignment: .leading, spacing: 3) {
        Text(book.title).font(.subheadline.bold()).lineLimit(1)
        Text(book.place).font(.caption).foregroundColor(.white.opacity(0.7)).lineLimit(1)
        ProgressLine(percent: book.percent)
      }
    }
    .accessibilityElement(children: .combine)
  }
}

struct ShelfView: View {
  @Environment(\.widgetFamily) private var family
  let shelf: Shelf

  var body: some View {
    if shelf.items.isEmpty {
      Text(shelf.empty)
        .font(.footnote)
        .multilineTextAlignment(.center)
        .foregroundColor(.white.opacity(0.7))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    } else if family == .systemSmall {
      let book = shelf.items[0]
      VStack(alignment: .leading, spacing: 6) {
        Cover(book: book)
          .frame(width: 54, height: 78)
          .clipShape(RoundedRectangle(cornerRadius: 8))
        Spacer(minLength: 0)
        Text(book.title).font(.footnote.bold()).lineLimit(2)
        ProgressLine(percent: book.percent)
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
      .widgetURL(book.link)
    } else {
      VStack(alignment: .leading, spacing: 8) {
        if family == .systemLarge {
          Text(shelf.heading).font(.caption.bold()).foregroundColor(.white.opacity(0.7))
        }
        ForEach(shelf.items.prefix(family == .systemLarge ? 4 : 2)) { book in
          if let link = book.link {
            Link(destination: link) { BookRow(book: book) }
          }
        }
        Spacer(minLength: 0)
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
  }
}

extension View {
  /// iOS 17 draws the background itself, and adds margins with it.
  @ViewBuilder fileprivate func onDark() -> some View {
    let dark = Color(white: 0.08)
    if #available(iOS 17, *) {
      containerBackground(dark, for: .widget)
    } else {
      padding(16).background(dark)
    }
  }
}

@main
struct CosmicWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "continue", provider: ShelfProvider()) { entry in
      ShelfView(shelf: entry.shelf).foregroundColor(.white).onDark()
    }
    .configurationDisplayName("widget_name")
    .description("widget_description")
    .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
  }
}
