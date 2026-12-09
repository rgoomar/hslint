{-# LANGUAGE OverloadedRecordUpdate, RebindableSyntax, OverloadedRecordDot #-}
module M where
f (x { a = 1, .. }) = 1
