// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete (MSIX): was `NyuChangePackage` tun soll
/// Der Text ist der vollständige Pfad eines Pakets oder Bündels. Der Kernel sieht es an und fragt den Benutzer.
pub const PACKAGE_INSTALL: u32 = 1;
/// Der Text ist der volle Name eines installierten Pakets. Das bestätigt ein Administrator.
pub const PACKAGE_REMOVE: u32 = 2;
