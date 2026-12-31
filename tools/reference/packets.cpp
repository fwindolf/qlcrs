// Runs a network plugin of QLC+ and writes down what it does: packets <plugin.so> < file > new file
//
// The packets never leave this program. The file has one step per line, universes counted from 0:
//     output <universe> [<setting>=<value>]...   opens an output on 127.0.0.1
//     input <universe> [<setting>=<value>]...    opens an input there
//     frame <universe> <value>...                one tick with these values for the used channels
//     feedback <universe> <channel> <value> [<path>]
//     receive <port> <byte>...                   hands a packet to the plugin
// Bytes are hexadecimal, `*` and a count repeat one. A packet to be sent is printed as
//     sent <address>:<port> <byte>...
// and an input as
//     value <universe> <channel> <value> [<path>]
// below its step. These lines are left out when a file is read, so a file can be made anew from itself.

#include <arpa/inet.h>
#include <sys/socket.h>
#include <unistd.h>

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QPluginLoader>
#include <QRegularExpression>
#include <QTextStream>
#include <QUdpSocket>

#include "qlcioplugin.h"

static QTextStream out(stdout);

static QString toText(const QByteArray &bytes)
{
    QStringList words;
    for (int i = 0; i < bytes.size();)
    {
        int end = i + 1;
        while (end < bytes.size() && bytes[end] == bytes[i])
            end++;
        QString byte = QString::number(uchar(bytes[i]), 16).rightJustified(2, '0');
        words << (end - i > 1 ? byte + "*" + QString::number(end - i) : byte);
        i = end;
    }
    return words.join(' ');
}

static QByteArray toBytes(const QStringList &words)
{
    QByteArray bytes;
    for (const QString &word : words)
    {
        QStringList parts = word.split('*');
        bytes.append(QByteArray(parts.value(1, "1").toInt(), char(parts[0].toInt(nullptr, 16))));
    }
    return bytes;
}

// The plugins find this one before that of Qt.
qint64 QUdpSocket::writeDatagram(const char *data, qint64 size, const QHostAddress &address, quint16 port)
{
    // A reply goes to the sender, whose address has the form of IPv6 where the computer has it.
    out << "sent " << QHostAddress(address.toIPv4Address()).toString() << ":" << port << " " << toText(QByteArray(data, int(size))) << "\n";
    return size;
}

static void wait(int ms)
{
    QElapsedTimer timer;
    timer.start();
    while (timer.elapsed() < ms)
        QCoreApplication::processEvents(QEventLoop::AllEvents, 5);
}

static void receive(quint16 port, const QByteArray &bytes)
{
    int from = socket(AF_INET, SOCK_DGRAM, 0);
    sockaddr_in to{};
    to.sin_family = AF_INET;
    to.sin_port = htons(port);
    to.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (sendto(from, bytes.data(), size_t(bytes.size()), 0, reinterpret_cast<sockaddr *>(&to), sizeof to) < 0)
        qFatal("cannot reach port %d", port);
    close(from);
    wait(100);
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    QCoreApplication::setOrganizationName("qlcrs");
    qInstallMessageHandler([](QtMsgType type, const QMessageLogContext &, const QString &text) {
        if (type == QtWarningMsg || type == QtCriticalMsg || type == QtFatalMsg)
            fprintf(stderr, "%s\n", qPrintable(text));
        if (type == QtFatalMsg)
            exit(1);
    });
    QPluginLoader loader(argv[1]);
    auto plugin = qobject_cast<QLCIOPlugin *>(loader.instance());
    if (!plugin)
        qFatal("%s", qPrintable(loader.errorString()));
    plugin->init();
    int line = plugin->outputs().indexOf(QRegularExpression(".*127\\.0\\.0\\.1.*"));
    if (line < 0)
        qFatal("no line for 127.0.0.1");
    QObject::connect(plugin, &QLCIOPlugin::valueChanged,
        [](quint32 universe, quint32, quint32 channel, uchar value, const QString &path) {
            out << "value " << universe << " " << channel << " " << value;
            out << (path.isEmpty() ? "" : " " + path) << "\n";
        });

    QMap<quint32, QByteArray> frames;
    QTextStream in(stdin);
    while (!in.atEnd())
    {
        QString step = in.readLine();
        if (step.startsWith("sent ") || step.startsWith("value "))
            continue;
        out << step << Qt::endl;
        if (step.isEmpty() || step.startsWith('#'))
            continue;
        QStringList words = step.split(' ');
        QString kind = words.takeFirst();
        quint32 universe = words.takeFirst().toUInt();
        if (kind == "output" || kind == "input")
        {
            bool output = kind == "output";
            if (!(output ? plugin->openOutput(line, universe) : plugin->openInput(line, universe)))
                qFatal("cannot open universe %d", universe);
            for (const QString &setting : words)
                plugin->setParameter(universe, line, output ? QLCIOPlugin::Output : QLCIOPlugin::Input,
                                     setting.section('=', 0, 0), setting.section('=', 1));
        }
        else if (kind == "frame")
        {
            // The engine compares the used channels with those of the last tick.
            QByteArray values = toBytes(words);
            QByteArray last = frames.value(universe, QByteArray(512, 0));
            plugin->writeUniverse(universe, line, values, !last.startsWith(values));
            frames[universe] = last.replace(0, values.size(), values);
        }
        else if (kind == "feedback")
            plugin->sendFeedBack(universe, line, words[0].toUInt(), uchar(words[1].toUInt(nullptr, 16)), QVariant(words.value(2)));
        else if (kind == "receive")
            receive(quint16(universe), toBytes(words));
        else
            qFatal("unknown step %s", qPrintable(kind));
        out.flush();
    }
    return 0;
}
