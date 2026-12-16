package maverick.saf;

import android.app.Activity;
import android.content.Intent;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Android Storage Access Framework adapter for Maverick-8C.
 *
 * The Rust side owns mesh parsing and serialization. This class only obtains
 * user-granted document streams and transfers their bytes through JNI.
 */
public final class SafBridge {
    private static final int REQUEST_OPEN_DOCUMENT = 0x4D81;
    private static final int REQUEST_CREATE_DOCUMENT = 0x4D82;
    private static final int MAX_DOCUMENT_BYTES = 128 * 1024 * 1024;

    private static Activity activity;
    private static boolean requestPending;

    public SafBridge() {}

    public static native void nativeInit();

    public static void initializeNative() { nativeInit(); }

    public static void attach(Activity host) {
        activity = host;
    }

    public static boolean isRequestPending() {
        return requestPending;
    }

    public boolean copyToClipboard(String text) {
        if (activity == null || text == null) return false;
        try {
            ClipboardManager clipboard = (ClipboardManager) activity.getSystemService(Context.CLIPBOARD_SERVICE);
            if (clipboard == null) return false;
            clipboard.setPrimaryClip(ClipData.newPlainText("Maverick-8C MCP", text));
            return true;
        } catch (RuntimeException error) {
            return false;
        }
    }

    public boolean openDocument() {
        if (!beginRequest()) return false;

        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
            "model/obj",
            "model/stl",
            "application/octet-stream",
            "application/json",
            "text/plain"
        });

        try {
            activity.startActivityForResult(intent, REQUEST_OPEN_DOCUMENT);
            return true;
        } catch (RuntimeException error) {
            requestPending = false;
            nativeOnImportResult(null, null, null, error.getMessage());
            return false;
        }
    }

    public boolean createDocument(String fileName, String mimeType) {
        if (!beginRequest()) return false;

        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType(mimeType == null ? "application/octet-stream" : mimeType);
        intent.putExtra(Intent.EXTRA_TITLE, fileName == null ? "model.obj" : fileName);

        try {
            activity.startActivityForResult(intent, REQUEST_CREATE_DOCUMENT);
            return true;
        } catch (RuntimeException error) {
            requestPending = false;
            nativeOnExportResult(null, error.getMessage());
            return false;
        }
    }

    public static boolean handleActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != REQUEST_OPEN_DOCUMENT && requestCode != REQUEST_CREATE_DOCUMENT) {
            return false;
        }

        requestPending = false;
        if (resultCode != Activity.RESULT_OK || data == null || data.getData() == null) {
            if (requestCode == REQUEST_OPEN_DOCUMENT) {
                nativeOnImportResult(null, null, null, "Document selection cancelled.");
            } else {
                nativeOnExportResult(null, "Document creation cancelled.");
            }
            return true;
        }

        Uri uri = data.getData();
        if (requestCode == REQUEST_OPEN_DOCUMENT) {
            readDocument(uri);
        } else {
            writeDocument(uri);
        }
        return true;
    }

    private static boolean beginRequest() {
        if (activity == null || requestPending) return false;
        requestPending = true;
        return true;
    }

    private static void readDocument(Uri uri) {
        String displayName = queryDisplayName(uri);
        String mimeType = activity.getContentResolver().getType(uri);

        try (InputStream input = activity.getContentResolver().openInputStream(uri);
             ByteArrayOutputStream output = new ByteArrayOutputStream()) {
            if (input == null) throw new IOException("Unable to open selected document.");

            byte[] buffer = new byte[16 * 1024];
            int total = 0;
            int count;
            while ((count = input.read(buffer)) != -1) {
                total += count;
                if (total > MAX_DOCUMENT_BYTES) {
                    throw new IOException("Document exceeds the 128 MiB import limit.");
                }
                output.write(buffer, 0, count);
            }

            nativeOnImportResult(output.toByteArray(), displayName, mimeType, null);
        } catch (Exception error) {
            nativeOnImportResult(null, displayName, mimeType, error.getMessage());
        }
    }

    private static void writeDocument(Uri uri) {
        String displayName = queryDisplayName(uri);
        try (OutputStream output = activity.getContentResolver().openOutputStream(uri, "w")) {
            if (output == null) throw new IOException("Unable to open destination document.");

            byte[] content = nativeGetPendingExportBytes();
            if (content == null) throw new IOException("No mesh data is waiting to be exported.");
            if (content.length > MAX_DOCUMENT_BYTES) {
                throw new IOException("Export exceeds the 128 MiB limit.");
            }

            output.write(content);
            output.flush();
            nativeOnExportResult(displayName, null);
        } catch (Exception error) {
            nativeOnExportResult(displayName, error.getMessage());
        }
    }

    private static String queryDisplayName(Uri uri) {
        try (Cursor cursor = activity.getContentResolver().query(
                uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0) return cursor.getString(column);
            }
        } catch (RuntimeException ignored) {
            // Some document providers do not expose DISPLAY_NAME.
        }
        return uri.getLastPathSegment();
    }

    private static native void nativeOnImportResult(
        byte[] content, String displayName, String mimeType, String error);
    private static native void nativeOnExportResult(String displayName, String error);
    private static native byte[] nativeGetPendingExportBytes();
}
