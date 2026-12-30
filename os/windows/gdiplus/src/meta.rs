// SPDX-License-Identifier: GPL-2.0-or-later
//! Metadateien: Bilder, die aus Zeichenbefehlen bestehen. Die gibt es noch nicht.
#[allow(unused_imports)]
use crate::*;

refused! {
    GdipCreateMetafileFromEmf(3) GdipCreateMetafileFromFile(2) GdipCreateMetafileFromStream(2) GdipCreateMetafileFromWmf(4) GdipCreateMetafileFromWmfFile(3)
    GdipGetHemfFromMetafile(2) GdipGetMetafileDownLevelRasterizationLimit(2) GdipSetMetafileDownLevelRasterizationLimit(2)
    GdipGetMetafileHeaderFromEmf(2) GdipGetMetafileHeaderFromFile(2) GdipGetMetafileHeaderFromMetafile(2) GdipGetMetafileHeaderFromStream(2) GdipGetMetafileHeaderFromWmf(3)
    GdipPlayMetafileRecord(5) GdipRecordMetafile(6) GdipRecordMetafileI(6) GdipRecordMetafileFileName(7) GdipRecordMetafileFileNameI(7)
    GdipRecordMetafileStream(7) GdipRecordMetafileStreamI(7) GdipComment(3) GdipEnumerateMetafileDestPoint(6) GdipEnumerateMetafileDestPointI(6)
    GdipEnumerateMetafileDestRect(6) GdipEnumerateMetafileDestRectI(6) GdipEnumerateMetafileDestPoints(7) GdipEnumerateMetafileDestPointsI(7)
}
