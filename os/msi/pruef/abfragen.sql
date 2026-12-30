SELECT `File`,`Dir` FROM `File`,`Component` WHERE `Component_`=`Component`
SELECT `File`,`Dir` FROM `Component`,`File` WHERE `Component_`=`Component`
SELECT `File`.`File`,`Component`.`Dir` FROM `File`,`Component` WHERE `File`.`Component_`=`Component`.`Component` AND `Component`.`Attr`=1
SELECT `File`,`Component` FROM `File`,`Component`
SELECT * FROM `File`,`Component` WHERE `Component_`=`Component`
SELECT `File` FROM `File` ORDER BY `Size`
SELECT `File` FROM `File` ORDER BY `Seq`,`Size`
SELECT `File` FROM `File` ORDER BY `File`
SELECT `File` FROM `File` WHERE `Size`>97
SELECT `File` FROM `File` WHERE `Size`>=97 AND `Seq`<=2
SELECT `File` FROM `File` WHERE (`Size`=97 OR `Seq`=0) AND `Component_`='a'
SELECT `File` FROM `File` WHERE `Size`=97 OR `Seq`=0 AND `Component_`='b'
SELECT `File` FROM `File` WHERE `Name`='N1'
SELECT `File` FROM `File` WHERE `Name`>'n1'
SELECT `File` FROM `File` WHERE 97=`Size`
SELECT `File` FROM `File` WHERE `Size`='97'
SELECT `File` FROM `File` WHERE `Name`=97
SELECT `File` FROM `File` WHERE `Size`=`Seq`
SELECT `File` FROM `File` WHERE `Size`>`Seq`
SELECT `File` FROM `File` WHERE NOT `Size`=97
SELECT `File` FROM `File` WHERE `Size` IS NOT NULL
SELECT `File` FROM `File` WHERE `Size` = NULL
SELECT `File` FROM `File` WHERE `Size`>-5
SELECT `File` FROM `File` WHERE `Size`>+5
select `File` from `File` where `Size`=97
SELECT `file` FROM `File`
SELECT `File` FROM `file`
SELECT File FROM File
SELECT Name.X FROM File
SELECT `Nope` FROM `File`
SELECT `File.File` FROM `File`
SELECT `File`.File, 'x' FROM `File`
SELECT 5 FROM `File`
SELECT 'x',`File` FROM `File`
SELECT `Dir` FROM `File`,`File`
SELECT `Dir` FROM `File`,`Nope`
SELECT DISTINCT `Component_` FROM `File`
SELECT COUNT(*) FROM `File`
SELECT `File` AS `X` FROM `File`
SELECT `File` FROM `File` x
SELECT `File` FROM `File`;
SELECT `File` FROM `File` WHERE
SELECT  FROM `File`
SELECT `File`,`Attr` FROM `File`,`Component`,`FC` WHERE `C_`=`Component` AND `Component_`=`Component`
SELECT `C_`,`File` FROM `FC`,`File` WHERE `F_`='F' AND `Component_`=`C_` ORDER BY `C_`
SELECT `File` FROM `File` WHERE `File`=?	f1
SELECT `File` FROM `File` WHERE `Size`<?	99
SELECT `Component` FROM `Component` WHERE `Guid`=''
SELECT `Component` FROM `Component` WHERE `Guid`<>'x'
SELECT `Component` FROM `Component` WHERE `Guid`=`Guid`
SELECT `Component` FROM `Component` WHERE `Dir`<>'D1'
INSERT INTO `Component` VALUES ('q','','D',1)
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q','D',1) TEMPORARY
INSERT INTO `Component` (`Component`,`Dir`) VALUES ('q')
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q2','D','7')
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q3',5,7)
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q4','D',-32767)
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q5','D',-32768)
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q6','D',32767)
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('q7','D',32768)
INSERT INTO `Component` (`Component`,`Dir`,`Attr`,`Guid`) VALUES ('q8','D',1,'1234567890123456789012345678901234567890123')
INSERT INTO `Component` (`Attr`,`Component`,`Dir`) VALUES (4,'q9','D')
INSERT INTO `Component` (`Component`,`Dir`,`Attr`) VALUES ('it''s','D',1)
INSERT INTO `File` (`File`,`Component_`,`Size`,`Name`,`Seq`) VALUES ('g1','c',2147483647,'n',NULL)
INSERT INTO `File` (`File`,`Component_`,`Size`,`Name`,`Seq`) VALUES ('g2','c',-2147483647,'n',1)
INSERT INTO `File` (`File`,`Component_`,`Size`,`Name`,`Seq`) VALUES ('g3','c',-2147483648,'n',1)
INSERT INTO `File` (`File`,`Component_`,`Size`,`Name`,`Seq`) VALUES ('g4','c',4294967295,'n',1)
SELECT * FROM `Component`
SELECT * FROM `File`
UPDATE `Component` SET `Guid`='g', `Attr`=9 WHERE `Component`='a' OR `Component`='b'
UPDATE `Component` SET `Guid`=NULL
UPDATE `Component` SET `Guid`='' WHERE `Component`='a'
UPDATE `Component` SET `Dir`=NULL
UPDATE `Component`,`File` SET `Guid`='j' WHERE `Component`=`Component_`
SELECT * FROM `Component`
DELETE `FC` FROM `FC`,`Component` WHERE `C_`=`Component` AND `Component`='a'
DELETE FROM `Component` WHERE `Attr`=1
DELETE FROM `FC`
SELECT * FROM `FC`
CREATE TABLE `X` (`A` INT NOT NULL PRIMARY KEY `Z`)
CREATE TABLE `X` (`A` INT NOT NULL)
CREATE TABLE `X` (`A` INT NOT NULL, `A` INT PRIMARY KEY `A`)
CREATE TABLE `X` (`A` INT NOT NULL, `B` CHAR(300), `C` CHAR(256) PRIMARY KEY `A`)
CREATE TABLE `X` (`A` INT NOT NULL, `B` CHAR(255), `C` CHAR PRIMARY KEY `A`) HOLD
CREATE TABLE `Y` (`B` INT NOT NULL, `A` INT NOT NULL TEMPORARY PRIMARY KEY `B`)
CREATE TABLE `Y1` (`B` INT TEMPORARY PRIMARY KEY `B`)
CREATE TABLE `Y2` (`B` INT NOT NULL, `A` INT NOT NULL PRIMARY KEY `A`)
CREATE TABLE `ThisTableNameIsMuchLongerThan31CharactersReally` (`B` INT PRIMARY KEY `B`)
CREATE TABLE `Bad Name-1` (`B x` INT PRIMARY KEY `B x`)
SELECT * FROM `_Columns`
SELECT `Name` FROM `_Tables` WHERE `Name`='File'
SELECT `Number`,`Name` FROM `_Columns` WHERE `Table`='File'
DROP TABLE `Nope`
DROP TABLE `X`
SELECT `A` FROM `X`
ALTER TABLE `FC` ADD `Neu` CHAR(20)
ALTER TABLE `FC` ADD `Neu` CHAR(20)
ALTER TABLE `FC` ADD `Neu3` CHAR(20) NOT NULL
ALTER TABLE `FC` ADD `Neu2` CHAR(20) LOCALIZABLE HOLD
INSERT INTO `FC` (`F_`,`C_`,`Neu`) VALUES ('1','2','3')
SELECT * FROM `FC`
INSERT INTO `Q` (`A`) VALUES ('5')
SELECT * FROM `_Validation`
GRANT x
SELECT `Name` FROM `_Tables`
CREATE TABLE `Lang` (`K` CHAR(20) NOT NULL, `V` LONGCHAR, `N` LONG PRIMARY KEY `K`)
INSERT INTO `Lang` (`K`,`V`,`N`) VALUES (?,?,?)	umlaut	äöüß€	-2
INSERT INTO `Lang` (`K`,`V`) VALUES (?,?)	lang	LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL
INSERT INTO `Lang` (`K`,`V`) VALUES (?,?)	la	x