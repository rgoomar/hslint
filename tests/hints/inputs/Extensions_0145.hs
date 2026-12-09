{-# LANGUAGE InstanceSigs #-} 
instance Eq a => Eq (T a) where 
  (==) (T x) (T y) = x==y
