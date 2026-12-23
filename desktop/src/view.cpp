#include "livedebug-quick/src/main.rs.h"
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickPaintedItem>
#include <QQuickWindow>
#include <QPainter>
#include <QTimer>
#include <QSGGeometryNode>
#include <QSGFlatColorMaterial>

static QString text(const rust::String &s) {
    return QString::fromUtf8(s.data(), s.size());
}

class Wave : public QQuickPaintedItem {
    Q_OBJECT
public:
    const Recording *data = nullptr;
    Q_INVOKABLE void select(int channel, double zoom, double pan) {
        index = channel;
        scale = zoom;
        offset = pan;
        refresh();
    }
    Q_INVOKABLE QString sample(double fraction) const {
        return data ? text(data->cursor(index, scale, offset, fraction)) : QString();
    }
    void refresh() {
        if (!data || width() < 1) return;
        auto samples = data->points(index, int(width()), scale, offset);
        line.clear();
        for (auto p : samples) line << QPointF(p.x * width(), p.y * height());
        update();
    }
    void paint(QPainter *p) override {
        p->setRenderHint(QPainter::Antialiasing);
        p->setPen(QPen(color, 1.6));
        if (line.size() == 1) p->drawEllipse(line.first(), 2, 2);
        else p->drawPolyline(line);
    }
protected:
    void geometryChange(const QRectF &now, const QRectF &old) override {
        QQuickPaintedItem::geometryChange(now, old);
        if (now.size() != old.size()) refresh();
    }
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *d) override {
        if (window()->rendererInterface()->graphicsApi() == QSGRendererInterface::Software)
            return QQuickPaintedItem::updatePaintNode(old, d);
        auto node = static_cast<QSGGeometryNode *>(old);
        if (!node) {
            node = new QSGGeometryNode;
            node->setGeometry(new QSGGeometry(QSGGeometry::defaultAttributes_Point2D(), 0));
            node->setFlag(QSGNode::OwnsGeometry);
            auto material = new QSGFlatColorMaterial;
            material->setColor(color);
            node->setMaterial(material);
            node->setFlag(QSGNode::OwnsMaterial);
        }
        auto g = node->geometry();
        g->setDrawingMode(line.size() == 1 ? QSGGeometry::DrawPoints : QSGGeometry::DrawLineStrip);
        g->allocate(line.size());
        auto vertices = g->vertexDataAsPoint2D();
        for (auto p : line) (vertices++)->set(p.x(), p.y());
        node->markDirty(QSGNode::DirtyGeometry);
        return node;
    }
private:
    QColor color{"#62dfce"};
    QPolygonF line;
    int index = 0;
    double scale = 1, offset = 0;
};

int run_view(rust::Box<Recording> data, rust::Str source, bool smoke) {
    int argc = 1;
    char name[] = "livedebug-quick";
    char *argv[] = {name, nullptr};
    QGuiApplication app(argc, argv);
    qmlRegisterType<Wave>("LiveDebug", 1, 0, "Wave");
    QQmlApplicationEngine engine;
    QStringList channels;
    for (const auto &s : data->names()) channels << text(s);
    engine.setInitialProperties({{"channels", channels}});
    engine.loadData(QByteArray(source.data(), source.size()));
    if (engine.rootObjects().isEmpty()) return 1;
    auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window) return 1;
    auto wave = window->findChild<Wave *>();
    if (!wave) return 1;
    wave->data = &*data;
    wave->refresh();
    if (smoke) {
        // Exercise the same selection and viewport callbacks as the controls.
        QTimer::singleShot(100, window, [wave, count = channels.size()] {
            wave->select(count - 1, 4, 0.5);
        });
        QTimer::singleShot(250, window, [wave] { wave->select(0, 1, 0); });
        QTimer::singleShot(550, window, [window, wave] {
            const auto image = window->grabWindow();
            int pixels = 0;
            for (int y = 0; y < image.height(); ++y)
                for (int x = 0; x < image.width(); ++x) {
                    auto c = image.pixelColor(x, y);
                    if (c.green() > 155 && c.green() - c.red() > 60) ++pixels;
                }
            qInfo() << "Wave pixels:" << pixels << "API:" << window->rendererInterface()->graphicsApi();
            QCoreApplication::exit(pixels && !wave->sample(0.5).isEmpty() ? 0 : 1);
        });
    }
    return app.exec();
}
#include "view.moc"
