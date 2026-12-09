{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}
module M where
f (do { rec { a.b } }) = 1
